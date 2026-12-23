# Сворачивание и разворачивание окна «Пульса» на настоящем Windows: снимает сам экран 1,2 с после каждого действия и сравнивает
# каждый кадр с последним. Кадр со старым масштабом или размером даёт большую разницу. Строки FRM; снимки — SHOT.
param([string]$Exe, [string]$Label)
Add-Type -ReferencedAssemblies System.Drawing, System.Windows.Forms @'
using System; using System.Drawing; using System.Drawing.Imaging; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.IO; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
  public struct R { public int L, T, Rt, B; }
  static byte[] Px(Bitmap b) { var d = b.LockBits(new Rectangle(0, 0, b.Width, b.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb); var a = new byte[d.Stride * b.Height]; Marshal.Copy(d.Scan0, a, 0, a.Length); b.UnlockBits(d); return a; }
  public static string Do(IntPtr h, int cmd, string name, int ms) {
    var S = System.Windows.Forms.Screen.PrimaryScreen.Bounds; var fs = new List<Bitmap>(); var ts = new List<long>(); var rs = new List<R>();
    ShowWindow(h, cmd); var w = Stopwatch.StartNew();
    while (w.ElapsedMilliseconds < ms) { ts.Add(w.ElapsedMilliseconds); R r; GetWindowRect(h, out r); rs.Add(r); var b = new Bitmap(S.Width, S.Height, PixelFormat.Format32bppRgb); using (var g = Graphics.FromImage(b)) g.CopyFromScreen(0, 0, 0, 0, S.Size); fs.Add(b); System.Threading.Thread.Sleep(4); }
    var last = Px(fs[fs.Count - 1]); var o = new StringBuilder(); double prev = -1; int shots = 0;
    for (int i = 0; i < fs.Count; i++) { var p = Px(fs[i]); int n = 0, c = 0; for (int k = 0; k < p.Length; k += 16) { c++; if (Math.Abs(p[k] - last[k]) + Math.Abs(p[k + 1] - last[k + 1]) + Math.Abs(p[k + 2] - last[k + 2]) > 60) n++; }
      double d = Math.Round(100.0 * n / c, 1); if (Math.Abs(d - prev) >= 0.4) { o.AppendLine("FRM " + name + " " + ts[i] + "мс разница " + d + "% окно " + rs[i].L + "," + rs[i].T + " " + (rs[i].Rt - rs[i].L) + "x" + (rs[i].B - rs[i].T));
        if (shots < 5 || i == fs.Count - 1) { shots++; using (var s = new Bitmap(fs[i], S.Width / 2, S.Height / 2)) using (var m = new MemoryStream()) { s.Save(m, ImageFormat.Jpeg); var e = Convert.ToBase64String(m.ToArray()); for (int q = 0; q < e.Length; q += 4000) o.AppendLine("SHOT " + name + "-" + ts[i] + " " + e.Substring(q, Math.Min(4000, e.Length - q))); } } }
      prev = d; }
    o.AppendLine("FRM " + name + " кадров " + fs.Count); foreach (var f in fs) f.Dispose(); return o.ToString();
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null
$p = Start-Process $Exe -PassThru; Start-Sleep 22; $p = Get-Process -Id $p.Id -ErrorAction SilentlyContinue; Write-Host "FRM $Label окно: $($p.MainWindowTitle)"
if (-not $p -or $p.MainWindowHandle -eq 0) { Write-Host "FRM $Label нет окна"; exit 0 }
$h = $p.MainWindowHandle; [W]::SetForegroundWindow($h) | Out-Null; [W]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, 3) | Out-Null; Start-Sleep 1   # поверх окна самого раннера
foreach ($k in 1..2) { [W]::ShowWindow($h, 6) | Out-Null; Start-Sleep 2; Write-Host ([W]::Do($h, 9, "$Label-обычное-$k", 1200)); Start-Sleep 1 }
Write-Host ([W]::Do($h, 3, "$Label-на-весь-экран", 1200)); Start-Sleep 1
foreach ($k in 1..2) { [W]::ShowWindow($h, 6) | Out-Null; Start-Sleep 2; Write-Host ([W]::Do($h, 9, "$Label-полное-$k", 1200)); Start-Sleep 1 }
Write-Host ([W]::Do($h, 9, "$Label-в-окно", 1200)); Start-Sleep 1
Stop-Process -Id $p.Id -Force; Start-Sleep 3
