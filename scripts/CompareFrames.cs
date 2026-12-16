using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.Runtime.InteropServices;

internal static class CompareFrames
{
    private static byte[] Read(Bitmap image)
    {
        var bounds = new Rectangle(0, 0, image.Width, image.Height);
        var data = image.LockBits(bounds, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try
        {
            int stride = checked(image.Width * 4);
            var pixels = new byte[checked(stride * image.Height)];
            for (int y = 0; y < image.Height; y++)
                Marshal.Copy(IntPtr.Add(data.Scan0, y * data.Stride), pixels, stride * y, stride);
            return pixels;
        }
        finally { image.UnlockBits(data); }
    }

    private static int Main(string[] args)
    {
        if (args.Length != 2) { Console.Error.WriteLine("Usage: Luffy.Compare.exe reference.png candidate.png"); return 2; }
        try
        {
            using (var reference = new Bitmap(args[0]))
            using (var candidate = new Bitmap(args[1]))
            {
                if (reference.Size != candidate.Size) throw new ArgumentException("Capture sizes differ. Supply aligned frames.");
                int w = reference.Width, h = reference.Height;
                var a = Read(reference);
                var b = Read(candidate);
                double error = 0, total = 0;
                for (int top = 0; top < h; top += 8)
                for (int left = 0; left < w; left += 8)
                {
                    double sx = 0, sy = 0, xx = 0, yy = 0, xy = 0, n = 0;
                    for (int row = top; row < Math.Min(top + 8, h); row++)
                    for (int col = left; col < Math.Min(left + 8, w); col++)
                    {
                        int i = (row * w + col) * 4;
                        double x = .114*a[i] + .587*a[i+1] + .299*a[i+2];
                        double y = .114*b[i] + .587*b[i+1] + .299*b[i+2];
                        sx += x; sy += y; xx += x*x; yy += y*y; xy += x*y; n++;
                        for (int c = i; c < i+3; c++) error += (a[c]-b[c])*(a[c]-b[c]);
                    }
                    sx /= n; sy /= n;
                    total += n * (2*sx*sy + 6.5025) * (2*(xy/n - sx*sy) + 58.5225)
                        / ((sx*sx + sy*sy + 6.5025) * (xx/n - sx*sx + yy/n - sy*sy + 58.5225));
                }
                double count = (double)w*h;
                double psnr = 10*Math.Log10(65025*count*3/error);
                Console.WriteLine(String.Format(CultureInfo.InvariantCulture,
                    "Width={0} Height={1} RGB_PSNR_dB={2:F5} Luma_SSIM_8x8={3:F8}", w,h,psnr,total/count));
                return 0;
            }
        }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 1; }
    }
}
