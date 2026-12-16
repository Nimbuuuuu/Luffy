using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal static class LocalLauncherCheck
{
    private const BindingFlags Private = BindingFlags.NonPublic | BindingFlags.Instance;
    private static readonly string Root = AppDomain.CurrentDomain.BaseDirectory;
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer();

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length > 0 && args[0] == "run") return WriteCapture(args);
        try
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            var current = Assembly.LoadFile(args[0]);
            foreach (string resource in new[] { "Vodka.GetRuntimes.ps1", "Vodka.Waterfront.jpg" })
                using (var stream = current.GetManifestResourceStream(resource))
                    if (stream == null || stream.Length == 0) throw new InvalidOperationException("Missing " + resource);
            Expect(current.GetName().Version.ToString(), "0.1.3.0");
            var baseline = args.Length == 2 ? Assembly.LoadFile(args[1]) : null;
            Directory.CreateDirectory(Path.Combine(Root, "shader-replace"));
            var game = Directory.CreateDirectory(Path.Combine(Root, "fixture game")).FullName;
            var gameExe = Path.Combine(game, "game_scarlett_master.exe");
            File.WriteAllText(gameExe, "");
            foreach (bool accuracy in new[] { false, true })
            {
                var config = new Dictionary<string, object> {
                    { "Game", game }, { "Runtime", Assembly.GetExecutingAssembly().Location },
                    { "Cache", Path.Combine(Root, "cache") }, { "Story", Path.Combine(Root, "story") },
                    { "Resolution", "1920x1080" }, { "Fps", accuracy ? "30" : "60" },
                    { "Upscaler", accuracy ? "off" : "dlss" }, { "Scale", "ultra quality" },
                    { "RayTracing", true }, { "RayReconstruction", !accuracy },
                    { "FrameGeneration", accuracy ? "Off" : "2x" }, { "TitleRenderScale", accuracy ? "1/1" : "Game default" },
                    { "Streaming", accuracy ? "Original title budgets" : "3072 MiB" }, { "SkipMovies", accuracy }
                };
                var actual = Run(current, config, true);
                if (baseline != null && actual != Run(baseline, config, false))
                    throw new InvalidOperationException("Runtime command, working directory or environment changed.");
                var result = Json.Deserialize<Dictionary<string, object>>(actual);
                var env = (Dictionary<string, object>)result["env"];
                Expect(result["cwd"], Root.TrimEnd(Path.DirectorySeparatorChar));
                Expect(env["LARP_FRAME_RATE"], accuracy ? "30" : "60");
                Expect(env["LARP_RT"], "hardware");
                Expect(env["LARP_RR"], accuracy ? "0" : "1");
                Expect(env["LARP_FRAME_GENERATION"], accuracy ? "0" : "2");
                Expect(env["LARP_CACHE_DIR"], config["Cache"]);
                Expect(env["LARP_DATA_DIR"], config["Story"]);
                var command = (ArrayList)result["args"];
                Expect(command[1], gameExe);
                Expect(command[command.Count - 1], accuracy ? "-skipToIIS" : "3072");
            }
            var max = Json.Deserialize<Dictionary<string, object>>(Run(current, new Dictionary<string, object> {
                { "Game", game }, { "Runtime", Assembly.GetExecutingAssembly().Location },
                { "Cache", Path.Combine(Root, "cache") }, { "Story", Path.Combine(Root, "story") },
                { "Resolution", "3840x2160" }, { "Fps", "game default" },
                { "Upscaler", "dlss" }, { "Scale", "performance" }, { "FrameGeneration", "2x" },
                { "Texture", "2 levels down" }, { "Distance", "50%" }, { "RayTracing", false },
                { "Mods", true }
            }, false, "MaxFidelity"));
            var maxEnv = (Dictionary<string, object>)max["env"];
            var maxArgs = (ArrayList)max["args"];
            Expect(maxArgs[4], "series-x");
            Expect(maxEnv["LARP_RESOLUTION"], "3840x2160");
            Expect(maxEnv.ContainsKey("LARP_FRAME_RATE"), false);
            Expect(maxEnv["LARP_UPSCALER"], "off");
            Expect(maxEnv["LARP_TITLE_RENDER_SCALE"], "1/1");
            Expect(maxEnv["LARP_FRAME_GENERATION"], "0");
            Expect(maxEnv["LARP_RR"], "0");
            Expect(maxEnv["LARP_RT"], "hardware");
            Expect(maxEnv["LARP_STREAM_BUDGET_MODE"], "title");
            Expect(maxEnv["LARP_DRAW_SCALE"], "100%");
            Expect(maxEnv.ContainsKey("LARP_TEXTURE_DETAIL"), false);
            Expect(maxEnv["LARP_SHADER_OPT"], "0xfffffcff");
            Expect(maxEnv["LARP_WAIT_PIPELINES"], "1");
            Expect(maxEnv["LARP_QUAD_VARIANT_WAIT"], "1");
            Expect(maxEnv["LARP_NO_MODS"], "1");
            foreach (string preset in new[] { "Accuracy", "Balanced", "LowSpec" })
            {
                var test = new Dictionary<string, object> {
                    { "Game", game }, { "Runtime", Assembly.GetExecutingAssembly().Location },
                    { "Cache", Path.Combine(Root, "cache") }, { "Story", Path.Combine(Root, "story") },
                    { "Upscaler", "dlss" }, { "FrameGeneration", "2x" }, { "RayReconstruction", true }
                };
                var result = Json.Deserialize<Dictionary<string, object>>(Run(current, test, false, "MaxFidelity", preset));
                var env = (Dictionary<string, object>)result["env"];
                bool strict = preset == "Accuracy", low = preset == "LowSpec";
                Expect(((ArrayList)result["args"])[4], "series-s");
                Expect(env["LARP_RESOLUTION"], low ? "1280x720" : "1920x1080");
                Expect(env["LARP_FRAME_RATE"], low ? "40" : "30");
                Expect(env["LARP_RT"], low ? "off" : "hardware");
                Expect(env["LARP_UPSCALER"], "off");
                Expect(env["LARP_FRAME_GENERATION"], "0");
                Expect(env["LARP_RR"], "0");
                Expect(env["LARP_WAIT_PIPELINES"], strict ? "1" : "0");
                foreach (string key in new[] { "LARP_TITLE_RENDER_SCALE", "LARP_SHADER_OPT", "LARP_STREAM_BUDGET_MODE", "LARP_QUAD_VARIANT_WAIT" })
                    Expect(env.ContainsKey(key), strict);
                Expect(env.ContainsKey("LARP_TEXTURE_DETAIL"), low);
                Console.WriteLine(preset + " transition passed.");
            }
            Console.WriteLine("Max Fidelity launch contract passed.");
            Console.WriteLine(baseline == null ? "Launch contract and telemetry passed." : "Original and Luffy launch contracts match in both profiles. Telemetry passed.");
            return 0;
        }
        catch (Exception error)
        {
            Console.Error.WriteLine(error);
            return 1;
        }
    }

    private static int WriteCapture(string[] args)
    {
        var env = new SortedDictionary<string, string>(StringComparer.Ordinal);
        foreach (DictionaryEntry pair in Environment.GetEnvironmentVariables())
        {
            var key = (string)pair.Key;
            if (key.StartsWith("LARP_", StringComparison.OrdinalIgnoreCase)) env[key] = (string)pair.Value;
        }
        File.WriteAllText(Path.Combine(Root, "capture.json"), Json.Serialize(new {
            args, cwd = Environment.CurrentDirectory, env
        }));
        return 0;
    }

    private static string Run(Assembly assembly, Dictionary<string, object> config, bool checkTelemetry, params string[] presets)
    {
        File.WriteAllText(Path.Combine(Root, "local-profile.json"), Json.Serialize(config));
        var capture = Path.Combine(Root, "capture.json");
        File.Delete(capture);
        var type = assembly.GetType("LauncherWindow", true);
        using (var window = (Form)Activator.CreateInstance(type, true))
        {
            window.Show();
            Application.DoEvents();
            foreach (string preset in presets) type.GetMethod(preset, Private).Invoke(window, null);
            ((Button)type.GetField("play", Private).GetValue(window)).PerformClick();
            var child = type.GetField("child", Private);
            var clock = Stopwatch.StartNew();
            while (child.GetValue(window) != null && clock.Elapsed.TotalSeconds < 10)
            {
                Application.DoEvents();
                Thread.Sleep(15);
            }
            if (child.GetValue(window) != null || !File.Exists(capture))
                throw new InvalidOperationException("Launcher did not complete the fixture process.");
            if (checkTelemetry)
            {
                var observe = type.GetMethod("ObserveRenderMode", Private);
                var reduction = type.GetField("texturePressure", Private);
                observe.Invoke(window, new object[] { "streaming pressure: far streamed textures thinned level=2 pool_mb=3308" });
                Expect(reduction.GetValue(window), "   |   Far texture reduction 2/4");
                observe.Invoke(window, new object[] { "card memory summary card_mb=2248 level=0 pipelines=3278" });
                Expect(reduction.GetValue(window), "   |   Far texture reduction 0/4");
                observe.Invoke(window, new object[] { "host ray tracing: the device's ray-tracing tier tier=1.1" });
                observe.Invoke(window, new object[] { "host ray tracing: on, the triangles' positions are copied into a pool" });
                Expect(type.GetField("rtTier", Private).GetValue(window), "DXR tier 1.1");
                Expect(type.GetField("effectiveRt", Private).GetValue(window), "RT initialized");
                observe.Invoke(window, new object[] { "host ray tracing: dispatches of programs that pick structures from the heap 3, with no slot showing one 3" });
                Expect(type.GetField("effectiveRt", Private).GetValue(window), "RT initialized");
                observe.Invoke(window, new object[] { "host ray tracing: dispatches of programs that pick structures from the heap 7, with no slot showing one 3" });
                Expect(type.GetField("effectiveRt", Private).GetValue(window), "RT dispatches recorded with host structures");
                observe.Invoke(window, new object[] { "DLSS: feature made ray_reconstruction=true" });
                Expect(type.GetField("effectiveRr", Private).GetValue(window), "RR feature created");
                observe.Invoke(window, new object[] { "DLSS: feature made ray_reconstruction=false" });
                Expect(type.GetField("effectiveRr", Private).GetValue(window), "DLSS SR feature created");
                observe.Invoke(window, new object[] { "pipelines: draws and dispatches wait for every pipeline being made on=true" });
                Expect(type.GetField("effectivePipelineWait", Private).GetValue(window), "Runtime waits for pending draw pipelines");
            }
        }
        return File.ReadAllText(capture);
    }

    private static void Expect(object actual, object expected)
    {
        if (!Equals(actual, expected))
            throw new InvalidOperationException("Expected " + expected + ", got " + actual);
    }
}
