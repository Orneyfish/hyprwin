param(
    [string]$OutDir = "win-vm-artifacts"
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$reportPath = Join-Path $OutDir "windows-vm-report.txt"

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

$csharp = @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class WinCapture {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);

    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    public static void CaptureWindow(IntPtr hwnd, string outPath) {
        RECT r;
        if (!GetWindowRect(hwnd, out r)) {
            throw new InvalidOperationException("GetWindowRect failed");
        }
        int w = Math.Max(1, r.Right - r.Left);
        int h = Math.Max(1, r.Bottom - r.Top);
        using (var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb))
        using (var g = Graphics.FromImage(bmp)) {
            IntPtr hdc = g.GetHdc();
            try {
                bool ok = PrintWindow(hwnd, hdc, 2);
                if (!ok) {
                    PrintWindow(hwnd, hdc, 0);
                }
            } finally {
                g.ReleaseHdc(hdc);
            }
            bmp.Save(outPath, ImageFormat.Png);
        }
    }

    public static string PixelStats(string path) {
        using (var bmp = new Bitmap(path)) {
            int stepX = Math.Max(1, bmp.Width / 80);
            int stepY = Math.Max(1, bmp.Height / 60);
            int total = 0;
            int bright = 0;
            for (int y = 0; y < bmp.Height; y += stepY) {
                for (int x = 0; x < bmp.Width; x += stepX) {
                    var c = bmp.GetPixel(x, y);
                    total++;
                    if (c.R > 28 || c.G > 28 || c.B > 28) {
                        bright++;
                    }
                }
            }
            return string.Format("{0}x{1} ({2}/{3} non-dark sampled pixels)", bmp.Width, bmp.Height, bright, total);
        }
    }

    public static IntPtr FindWindowByClass(string cls) {
        return FindWindow(cls, null);
    }

    public static bool FilesDiffer(string a, string b) {
        byte[] ba = System.IO.File.ReadAllBytes(a);
        byte[] bb = System.IO.File.ReadAllBytes(b);
        if (ba.Length != bb.Length) {
            return true;
        }
        for (int i = 0; i < ba.Length; i++) {
            if (ba[i] != bb[i]) {
                return true;
            }
        }
        return false;
    }
}
"@
$refs = @("System.Drawing")
if ($PSVersionTable.PSEdition -eq "Core") {
    $refs += @("System.Drawing.Common", "System.Drawing.Primitives")
}
Add-Type -TypeDefinition $csharp -ReferencedAssemblies $refs

$os = Get-CimInstance Win32_OperatingSystem
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$lines = @(
    "Windows VM Test Report",
    "======================",
    "OS Caption   : $($os.Caption)",
    "OS Version   : $($os.Version) (Build $($os.BuildNumber))",
    "CLR Version  : $([System.Environment]::OSVersion.VersionString)",
    "PrimaryScreen: $($bounds.Width)x$($bounds.Height)"
)

$shellProc = $null
$notepadProc = $null

try {
    $notepadProc = Start-Process "notepad.exe" -PassThru -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400

    $shellExe = (Resolve-Path ".\target\release\hyprwin-shell.exe").Path
    $stdoutLog = Join-Path $OutDir "shell-stdout.log"
    $stderrLog = Join-Path $OutDir "shell-stderr.log"
    $shellArgs = @(
        "--desktop",
        "--width", "1000",
        "--height", "720",
        "--tab", "performance",
        "--font", "C:\Windows\Fonts\segoeui.ttf",
        "--font-bold", "C:\Windows\Fonts\segoeuib.ttf",
        "--font-mono", "C:\Windows\Fonts\consola.ttf",
        "--auto-close-ms", "20000"
    )
    $shellProc = Start-Process -FilePath $shellExe -ArgumentList $shellArgs -NoNewWindow -RedirectStandardOutput $stdoutLog -RedirectStandardError $stderrLog -PassThru

    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 50; $i++) {
        $hwnd = [WinCapture]::FindWindowByClass("HyprWinCaelestiaShellWindow")
        if ($hwnd -eq [IntPtr]::Zero) {
            $shellProc.Refresh()
            if ($shellProc.MainWindowHandle -ne [IntPtr]::Zero) {
                $hwnd = $shellProc.MainWindowHandle
            }
        }
        if ($hwnd -ne [IntPtr]::Zero) {
            break
        }
        if ($shellProc.HasExited) {
            $outTxt = if (Test-Path $stdoutLog) { Get-Content $stdoutLog -Raw } else { "" }
            $errTxt = if (Test-Path $stderrLog) { Get-Content $stderrLog -Raw } else { "" }
            throw "hyprwin-shell.exe exited early with code $($shellProc.ExitCode): stdout=`"$outTxt`" stderr=`"$errTxt`""
        }
        Start-Sleep -Milliseconds 200
    }
    if ($hwnd -eq [IntPtr]::Zero) {
        $outTxt = if (Test-Path $stdoutLog) { Get-Content $stdoutLog -Raw } else { "" }
        $errTxt = if (Test-Path $stderrLog) { Get-Content $stderrLog -Raw } else { "" }
        throw "Timed out waiting for HyprWinCaelestiaShellWindow HWND (pid=$($shellProc.Id)): stdout=`"$outTxt`" stderr=`"$errTxt`""
    }

    [void][WinCapture]::ShowWindow($hwnd, 5)
    # SWP_NOSIZE (0x0001) | SWP_NOZORDER (0x0004)
    [void][WinCapture]::SetWindowPos($hwnd, [IntPtr]::Zero, 10, 10, 0, 0, 5)
    [void][WinCapture]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 900

    $rect = New-Object WinCapture+RECT
    [void][WinCapture]::GetWindowRect($hwnd, [ref]$rect)
    $lines += "Shell HWND   : $hwnd ($($rect.Right - $rect.Left)x$($rect.Bottom - $rect.Top) at ($($rect.Left),$($rect.Top)))"

    $desktopShot = Join-Path $OutDir "win2025-desktop-live.png"
    try {
        $bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
        $gfx = [System.Drawing.Graphics]::FromImage($bmp)
        $gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
        $gfx.Dispose()
        $bmp.Save($desktopShot, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $lines += "Desktop Shot : $desktopShot -> $([WinCapture]::PixelStats($desktopShot))"
    } catch {
        $lines += "Desktop Shot : CopyFromScreen skipped ($($_.Exception.Message))"
    }

    $perfShot = Join-Path $OutDir "win2025-printwindow-perf.png"
    [WinCapture]::CaptureWindow($hwnd, $perfShot)
    $perfStats = [WinCapture]::PixelStats($perfShot)
    $lines += "Perf Window  : $perfShot -> $perfStats"

    # Send Tab (WM_CHAR = 0x0102, wParam = 0x09) to switch live Performance -> Weather
    [void][WinCapture]::PostMessageW($hwnd, 0x0102, [IntPtr]0x09, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 900

    $weatherShot = Join-Path $OutDir "win2025-printwindow-weather.png"
    [WinCapture]::CaptureWindow($hwnd, $weatherShot)
    $weatherStats = [WinCapture]::PixelStats($weatherShot)
    $lines += "Weather Win  : $weatherShot -> $weatherStats"

    if (-not [WinCapture]::FilesDiffer($perfShot, $weatherShot)) {
        throw "WM_CHAR Tab did not change PrintWindow pixels between Performance and Weather"
    }
    $perfLen = (Get-Item $perfShot).Length
    $weatherLen = (Get-Item $weatherShot).Length
    $lines += "Interactive Tab Switch: VERIFIED (Performance PNG=${perfLen}B vs Weather PNG=${weatherLen}B)"
}
finally {
    if ($shellProc -and -not $shellProc.HasExited) {
        Stop-Process -Id $shellProc.Id -Force -ErrorAction SilentlyContinue
    }
    if ($notepadProc -and -not $notepadProc.HasExited) {
        Stop-Process -Id $notepadProc.Id -Force -ErrorAction SilentlyContinue
    }
    $lines | Set-Content -Path $reportPath -Encoding UTF8
    Get-Content $reportPath
}
