//! Fixed-size `#[repr(C)]` shared-memory cloak ledger model (`CreateFileMappingW`).
//!
//! Shared between the main compositor (`hyprwin.exe --daemon`) and the out-of-process
//! watchdog (`hyprwin.exe --watchdog`) so that abnormal termination (`TerminateProcess` or
//! access violations) never leaves managed windows hidden behind `DWMWA_CLOAK`.

use std::fmt;

/// Magic header identifying a valid [`SharedCloakLedgerBuffer`] (`"HYPR"` in ASCII).
pub const LEDGER_MAGIC: u32 = 0x4859_5052;

/// Binary layout version for [`SharedCloakLedgerBuffer`].
pub const LEDGER_VERSION: u32 = 1;

/// Maximum number of simultaneously cloaked windows tracked in shared memory.
pub const MAX_LEDGER_SLOTS: usize = 512;

const HEADER_BYTES: usize = 8;
const SLOT_BYTES: usize = 16;

/// Error returned when all [`MAX_LEDGER_SLOTS`] entries in a [`SharedCloakLedgerBuffer`] are occupied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerFullError;

impl fmt::Display for LedgerFullError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "shared cloak ledger capacity ({MAX_LEDGER_SLOTS} slots) exhausted"
        )
    }
}

impl std::error::Error for LedgerFullError {}

/// Single fixed-layout slot recording one cloaked native window (`HWND`) and its owning `pid`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LedgerSlot {
    /// Raw native window handle value (`HWND` cast to `u64`).
    pub hwnd: u64,
    /// Owning process ID (`GetWindowThreadProcessId`).
    pub pid: u32,
    /// Non-zero (`1`) when occupied, `0` when free.
    pub active: u32,
}

impl LedgerSlot {
    const fn empty() -> Self {
        Self {
            hwnd: 0,
            pid: 0,
            active: 0,
        }
    }

    const fn is_active(self) -> bool {
        self.active != 0
    }
}

/// Fixed-size `#[repr(C)]` shared-memory cloak ledger buffer.
///
/// Layout (8,200 bytes total, 8-byte aligned, zero internal padding):
/// - `magic`: [`LEDGER_MAGIC`] (`0x4859_5052`)
/// - `version`: [`LEDGER_VERSION`] (`1`)
/// - `slots`: `[LedgerSlot; MAX_LEDGER_SLOTS]`
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedCloakLedgerBuffer {
    pub magic: u32,
    pub version: u32,
    pub slots: [LedgerSlot; MAX_LEDGER_SLOTS],
}

impl Default for SharedCloakLedgerBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedCloakLedgerBuffer {
    /// Exact serialized byte size of [`SharedCloakLedgerBuffer`].
    pub const BYTE_SIZE: usize = HEADER_BYTES + (MAX_LEDGER_SLOTS * SLOT_BYTES);

    /// Creates a newly initialized shared cloak ledger buffer.
    pub const fn new() -> Self {
        Self {
            magic: LEDGER_MAGIC,
            version: LEDGER_VERSION,
            slots: [LedgerSlot::empty(); MAX_LEDGER_SLOTS],
        }
    }

    /// Initializes or resets the header magic/version and clears all slots.
    pub fn init(&mut self) {
        self.magic = LEDGER_MAGIC;
        self.version = LEDGER_VERSION;
        self.slots.fill(LedgerSlot::empty());
    }

    /// Returns `true` when `magic` and `version` match the expected ledger header.
    pub const fn validate_header(&self) -> bool {
        self.magic == LEDGER_MAGIC && self.version == LEDGER_VERSION
    }

    /// Records `hwnd` (owned by `pid`) as active in the ledger.
    ///
    /// Re-recording an already-active `hwnd` is idempotent: it updates `pid` in place
    /// without consuming an additional slot.
    ///
    /// # Errors
    /// Returns [`LedgerFullError`] if all [`MAX_LEDGER_SLOTS`] entries are occupied by other windows.
    pub fn record(&mut self, hwnd: u64, pid: u32) -> Result<(), LedgerFullError> {
        if let Some(existing) = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_active() && slot.hwnd == hwnd)
        {
            existing.pid = pid;
            return Ok(());
        }

        if let Some(free) = self.slots.iter_mut().find(|slot| !slot.is_active()) {
            *free = LedgerSlot {
                hwnd,
                pid,
                active: 1,
            };
            Ok(())
        } else {
            Err(LedgerFullError)
        }
    }

    /// Removes `hwnd` from the ledger, returning `true` if an active entry was cleared.
    pub fn remove(&mut self, hwnd: u64) -> bool {
        if !self.validate_header() {
            return false;
        }
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_active() && slot.hwnd == hwnd)
        {
            *slot = LedgerSlot::empty();
            true
        } else {
            false
        }
    }

    /// Clears `out` and drains every active `(hwnd, pid)` entry for crash recovery.
    pub fn drain_active(&mut self, out: &mut Vec<(u64, u32)>) {
        out.clear();
        if !self.validate_header() {
            return;
        }
        for slot in &mut self.slots {
            if slot.is_active() {
                out.push((slot.hwnd, slot.pid));
                *slot = LedgerSlot::empty();
            }
        }
    }

    /// Returns the number of active slots currently tracked.
    pub fn active_count(&self) -> usize {
        if !self.validate_header() {
            return 0;
        }
        self.slots.iter().filter(|slot| slot.is_active()).count()
    }

    /// Checks whether `bytes` starts with a valid [`LEDGER_MAGIC`] + [`LEDGER_VERSION`] header.
    pub fn has_valid_header_bytes(bytes: &[u8]) -> bool {
        let Some(magic) = read_u32_ne(bytes, 0) else {
            return false;
        };
        let Some(version) = read_u32_ne(bytes, 4) else {
            return false;
        };
        magic == LEDGER_MAGIC && version == LEDGER_VERSION
    }

    /// Checks whether `bytes` covers at least [`Self::BYTE_SIZE`] bytes and has a valid header.
    pub fn has_valid_buffer_bytes(bytes: &[u8]) -> bool {
        bytes.len() >= Self::BYTE_SIZE && Self::has_valid_header_bytes(bytes)
    }

    /// Serializes this buffer into `dst` in native-endian `#[repr(C)]` layout without `unsafe`.
    ///
    /// Returns `false` if `dst.len() < Self::BYTE_SIZE`.
    pub fn encode_bytes(&self, dst: &mut [u8]) -> bool {
        if dst.len() < Self::BYTE_SIZE {
            return false;
        }
        write_u32_ne(dst, 0, self.magic);
        write_u32_ne(dst, 4, self.version);
        for (idx, slot) in self.slots.iter().enumerate() {
            let base = HEADER_BYTES + (idx * SLOT_BYTES);
            write_u64_ne(dst, base, slot.hwnd);
            write_u32_ne(dst, base + 8, slot.pid);
            write_u32_ne(dst, base + 12, slot.active);
        }
        true
    }

    /// Deserializes a [`SharedCloakLedgerBuffer`] from `src` if its length and header are valid.
    pub fn decode_bytes(src: &[u8]) -> Option<Self> {
        if !Self::has_valid_buffer_bytes(src) {
            return None;
        }
        let mut out = Self::new();
        for (idx, slot) in out.slots.iter_mut().enumerate() {
            let base = HEADER_BYTES + (idx * SLOT_BYTES);
            slot.hwnd = read_u64_ne(src, base)?;
            slot.pid = read_u32_ne(src, base + 8)?;
            slot.active = read_u32_ne(src, base + 12)?;
        }
        Some(out)
    }
}

fn read_u32_ne(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    let arr: [u8; 4] = slice.try_into().ok()?;
    Some(u32::from_ne_bytes(arr))
}

fn read_u64_ne(bytes: &[u8], offset: usize) -> Option<u64> {
    let slice = bytes.get(offset..offset.checked_add(8)?)?;
    let arr: [u8; 8] = slice.try_into().ok()?;
    Some(u64::from_ne_bytes(arr))
}

fn write_u32_ne(dst: &mut [u8], offset: usize, value: u32) {
    if let Some(target) = dst.get_mut(offset..offset + 4) {
        target.copy_from_slice(&value.to_ne_bytes());
    }
}

fn write_u64_ne(dst: &mut [u8], offset: usize, value: u64) {
    if let Some(target) = dst.get_mut(offset..offset + 8) {
        target.copy_from_slice(&value.to_ne_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_size_and_header_validation() {
        assert_eq!(
            std::mem::size_of::<SharedCloakLedgerBuffer>(),
            SharedCloakLedgerBuffer::BYTE_SIZE
        );
        assert_eq!(std::mem::size_of::<LedgerSlot>(), SLOT_BYTES);

        let mut ledger = SharedCloakLedgerBuffer::new();
        assert!(ledger.validate_header());
        assert_eq!(ledger.active_count(), 0);

        ledger.magic = 0xDEAD_BEEF;
        assert!(!ledger.validate_header());
        assert_eq!(ledger.active_count(), 0);

        ledger.init();
        assert!(ledger.validate_header());
        assert_eq!(ledger.magic, LEDGER_MAGIC);
        assert_eq!(ledger.version, LEDGER_VERSION);
    }

    #[test]
    fn idempotent_rerecord_updates_pid_without_consuming_extra_slot() -> Result<(), LedgerFullError>
    {
        let mut ledger = SharedCloakLedgerBuffer::new();
        ledger.record(0x1001, 42)?;
        ledger.record(0x1001, 99)?;
        assert_eq!(ledger.active_count(), 1);

        let mut drained = Vec::new();
        ledger.drain_active(&mut drained);
        assert_eq!(drained, vec![(0x1001, 99)]);
        assert_eq!(ledger.active_count(), 0);
        Ok(())
    }

    #[test]
    fn remove_and_slot_reuse() -> Result<(), LedgerFullError> {
        let mut ledger = SharedCloakLedgerBuffer::new();
        ledger.record(10, 1000)?;
        ledger.record(20, 2000)?;
        ledger.record(30, 3000)?;
        assert_eq!(ledger.active_count(), 3);

        assert!(ledger.remove(20));
        assert!(!ledger.remove(20));
        assert_eq!(ledger.active_count(), 2);

        ledger.record(40, 4000)?;
        assert_eq!(ledger.active_count(), 3);
        assert_eq!(ledger.slots[1].hwnd, 40);
        assert_eq!(ledger.slots[1].pid, 4000);
        assert_eq!(ledger.slots[1].active, 1);
        Ok(())
    }

    #[test]
    fn capacity_limit_errors_at_512_slots() -> Result<(), LedgerFullError> {
        let mut ledger = SharedCloakLedgerBuffer::new();
        for idx in 0..MAX_LEDGER_SLOTS {
            let hwnd = (idx as u64) + 1;
            ledger.record(hwnd, 5000 + u32::try_from(idx).unwrap_or(0))?;
        }
        assert_eq!(ledger.active_count(), MAX_LEDGER_SLOTS);
        assert_eq!(ledger.record(99_999, 7777), Err(LedgerFullError));

        // Re-recording an already-tracked HWND still succeeds even at full capacity.
        ledger.record(1, 8888)?;
        assert_eq!(ledger.active_count(), MAX_LEDGER_SLOTS);

        // Removing one frees a slot for a new HWND.
        assert!(ledger.remove(1));
        ledger.record(99_999, 7777)?;
        assert_eq!(ledger.active_count(), MAX_LEDGER_SLOTS);
        Ok(())
    }

    #[test]
    fn crash_drain_recovery_and_safe_byte_helpers() -> Result<(), LedgerFullError> {
        let mut producer = SharedCloakLedgerBuffer::new();
        producer.record(0xABCD_0001, 111)?;
        producer.record(0xABCD_0002, 222)?;
        producer.record(0xABCD_0003, 333)?;
        assert!(producer.remove(0xABCD_0002));

        let mut shared_mem = vec![0u8; SharedCloakLedgerBuffer::BYTE_SIZE];
        assert!(producer.encode_bytes(&mut shared_mem));
        assert!(SharedCloakLedgerBuffer::has_valid_header_bytes(&shared_mem));
        assert!(SharedCloakLedgerBuffer::has_valid_buffer_bytes(&shared_mem));

        // Truncated or corrupted byte views must be rejected safely.
        assert!(!SharedCloakLedgerBuffer::has_valid_buffer_bytes(
            &shared_mem[..16]
        ));
        assert!(SharedCloakLedgerBuffer::decode_bytes(&shared_mem[..16]).is_none());

        let mut corrupted = shared_mem.clone();
        corrupted[0] ^= 0xFF;
        assert!(!SharedCloakLedgerBuffer::has_valid_header_bytes(&corrupted));
        assert!(SharedCloakLedgerBuffer::decode_bytes(&corrupted).is_none());

        // Simulated watchdog recovery from the shared-memory snapshot.
        let Some(mut watchdog_view) = SharedCloakLedgerBuffer::decode_bytes(&shared_mem) else {
            panic!("valid shared memory bytes failed to decode");
        };
        let mut recovered = vec![(999, 999)];
        watchdog_view.drain_active(&mut recovered);
        assert_eq!(recovered, vec![(0xABCD_0001, 111), (0xABCD_0003, 333)]);
        assert_eq!(watchdog_view.active_count(), 0);
        Ok(())
    }
}
