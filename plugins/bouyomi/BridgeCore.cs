// Yukkuri Studio <-> BouyomiChan bridge core.
// Loads the AquesTalk voice DLLs that ship with BouyomiChan and serves WAV synthesis over TCP
// (127.0.0.1:50801). Used both by the BouyomiChan plugin and by the standalone YukkuriBridge.exe.
// C# 5 / .NET Framework 4 compatible (compiled with the in-box csc.exe), must run as x86.
using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace YukkuriStudio.Bouyomi
{
    public sealed class AquesVoice
    {
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        private delegate IntPtr SyntheFn(byte[] koe, int speed, ref int size);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        private delegate void FreeFn(IntPtr wav);

        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        private static extern IntPtr LoadLibraryW(string path);
        [DllImport("kernel32.dll", CharSet = CharSet.Ansi)]
        private static extern IntPtr GetProcAddress(IntPtr h, string name);

        private readonly SyntheFn synthe;
        private readonly FreeFn free;
        private readonly object gate = new object();
        public readonly string Id;
        public readonly string Path;

        public AquesVoice(string id, string dllPath)
        {
            Id = id;
            Path = dllPath;
            // Copy to a unique file name so that several AquesTalk.dll can be loaded side by side.
            string dir = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "YukkuriStudioBridge");
            Directory.CreateDirectory(dir);
            string copy = System.IO.Path.Combine(dir, "AquesTalk_" + id + ".dll");
            try { File.Copy(dllPath, copy, true); } catch (IOException) { /* in use by a previous run: reuse */ }
            IntPtr h = LoadLibraryW(copy);
            if (h == IntPtr.Zero) throw new Exception("LoadLibrary failed: " + copy + " (" + Marshal.GetLastWin32Error() + ")");
            IntPtr ps = GetProcAddress(h, "AquesTalk_Synthe");
            IntPtr pf = GetProcAddress(h, "AquesTalk_FreeWave");
            if (ps == IntPtr.Zero || pf == IntPtr.Zero) throw new Exception("not an AquesTalk1 DLL: " + dllPath);
            synthe = (SyntheFn)Marshal.GetDelegateForFunctionPointer(ps, typeof(SyntheFn));
            free = (FreeFn)Marshal.GetDelegateForFunctionPointer(pf, typeof(FreeFn));
        }

        public byte[] Synthesize(string kana, int speed)
        {
            byte[] koe = Encoding.GetEncoding(932).GetBytes(kana + "\0");
            lock (gate)
            {
                int size = 0;
                IntPtr wav = synthe(koe, Math.Max(50, Math.Min(300, speed)), ref size);
                if (wav == IntPtr.Zero) throw new Exception("AquesTalk error " + size + " (" + kana + ")");
                byte[] data = new byte[size];
                Marshal.Copy(wav, data, 0, size);
                free(wav);
                return data;
            }
        }
    }

    public sealed class BridgeServer
    {
        public const string Version = "1.0.1";
        private readonly Dictionary<string, AquesVoice> voices = new Dictionary<string, AquesVoice>(StringComparer.OrdinalIgnoreCase);
        private readonly List<string> loadErrors = new List<string>();
        private TcpListener listener;
        private Thread thread;
        private volatile bool running;
        public Action<string> Log = delegate { };

        public static readonly string[] KnownIds = { "f1", "f2", "m1", "m2", "r1", "imd1", "dvd", "jgr" };

        /// Scan a BouyomiChan folder for AquesTalk voice DLLs. The voice id is the parent folder name
        /// (f1, m1, ...); a lone AquesTalk.dll is treated as f1.
        public void LoadVoices(string root)
        {
            if (!Directory.Exists(root)) { loadErrors.Add("folder not found: " + root); return; }
            foreach (string dll in Directory.GetFiles(root, "AquesTalk*.dll", SearchOption.AllDirectories))
            {
                string name = System.IO.Path.GetFileNameWithoutExtension(dll);
                if (name.IndexOf("Kanji", StringComparison.OrdinalIgnoreCase) >= 0) continue;
                string parent = new DirectoryInfo(System.IO.Path.GetDirectoryName(dll)).Name;
                string id = Array.IndexOf(KnownIds, parent.ToLowerInvariant()) >= 0 ? parent.ToLowerInvariant()
                          : name.Length > 10 && name.StartsWith("AquesTalk_") ? name.Substring(10).ToLowerInvariant()
                          : parent.ToLowerInvariant();
                if (voices.ContainsKey(id)) id = id + "_" + voices.Count;
                try { voices[id] = new AquesVoice(id, dll); Log("voice " + id + " <- " + dll); }
                catch (Exception e) { loadErrors.Add(e.Message); }
            }
            if (!voices.ContainsKey("f1") && voices.Count > 0)
            {
                foreach (var v in voices.Values) { voices["f1"] = v; break; }
            }
        }

        public int VoiceCount { get { return voices.Count; } }

        public void Start(int port)
        {
            listener = new TcpListener(IPAddress.Loopback, port);
            listener.Start();
            running = true;
            thread = new Thread(Loop) { IsBackground = true, Name = "YukkuriStudioBridge" };
            thread.Start();
            Log("listening on 127.0.0.1:" + port);
        }

        public void Stop()
        {
            running = false;
            try { if (listener != null) listener.Stop(); } catch { }
        }

        private void Loop()
        {
            while (running)
            {
                TcpClient c;
                try { c = listener.AcceptTcpClient(); } catch { break; }
                ThreadPool.QueueUserWorkItem(delegate { Serve(c); });
            }
        }

        private static string Esc(string s)
        {
            var sb = new StringBuilder();
            foreach (char ch in s ?? "")
            {
                if (ch == '"' || ch == '\\') sb.Append('\\').Append(ch);
                else if (ch < ' ') sb.AppendFormat("\\u{0:x4}", (int)ch);
                else sb.Append(ch);
            }
            return sb.ToString();
        }

        /// Minimal JSON string/number field reader (requests are flat objects).
        public static string Field(string json, string key)
        {
            string k = "\"" + key + "\"";
            int i = json.IndexOf(k, StringComparison.Ordinal);
            if (i < 0) return null;
            i = json.IndexOf(':', i + k.Length);
            if (i < 0) return null;
            i++;
            while (i < json.Length && char.IsWhiteSpace(json[i])) i++;
            if (i >= json.Length) return null;
            if (json[i] == '"')
            {
                var sb = new StringBuilder();
                for (i++; i < json.Length; i++)
                {
                    char ch = json[i];
                    if (ch == '\\' && i + 1 < json.Length)
                    {
                        char n = json[++i];
                        if (n == 'n') sb.Append('\n');
                        else if (n == 't') sb.Append('\t');
                        else if (n == 'u' && i + 4 < json.Length) { sb.Append((char)Convert.ToInt32(json.Substring(i + 1, 4), 16)); i += 4; }
                        else sb.Append(n);
                    }
                    else if (ch == '"') break;
                    else sb.Append(ch);
                }
                return sb.ToString();
            }
            int s = i;
            while (i < json.Length && json[i] != ',' && json[i] != '}') i++;
            return json.Substring(s, i - s).Trim();
        }

        private void Serve(TcpClient c)
        {
            using (c)
            {
                try
                {
                    c.ReceiveTimeout = 10000;
                    NetworkStream ns = c.GetStream();
                    var buf = new MemoryStream();
                    int b;
                    while ((b = ns.ReadByte()) >= 0 && b != '\n') buf.WriteByte((byte)b);
                    string req = Encoding.UTF8.GetString(buf.ToArray());
                    string cmd = Field(req, "cmd") ?? "";
                    if (cmd == "ping")
                    {
                        var ids = new List<string>();
                        foreach (var k in voices.Keys) ids.Add("\"" + Esc(k) + "\"");
                        var errs = new List<string>();
                        foreach (var e in loadErrors) errs.Add("\"" + Esc(e) + "\"");
                        Write(ns, "{\"ok\":true,\"version\":\"" + Version + "\",\"voices\":[" + string.Join(",", ids.ToArray()) + "],\"errors\":[" + string.Join(",", errs.ToArray()) + "]}\n", null);
                        return;
                    }
                    if (cmd != "synth") { Write(ns, "{\"ok\":false,\"error\":\"unknown cmd\"}\n", null); return; }
                    string kana = Field(req, "kana") ?? "";
                    string voice = Field(req, "voice") ?? "f1";
                    int speed;
                    if (!int.TryParse(Field(req, "speed") ?? "100", out speed)) speed = 100;
                    AquesVoice v;
                    if (!voices.TryGetValue(voice, out v) && !voices.TryGetValue("f1", out v))
                    {
                        Write(ns, "{\"ok\":false,\"error\":\"AquesTalk の声が見つかりません。棒読みちゃんのフォルダを確認してください\"}\n", null);
                        return;
                    }
                    byte[] wav = v.Synthesize(kana, speed);
                    Write(ns, "{\"ok\":true,\"bytes\":" + wav.Length + "}\n", wav);
                }
                catch (Exception e)
                {
                    try { Write(c.GetStream(), "{\"ok\":false,\"error\":\"" + Esc(e.Message) + "\"}\n", null); } catch { }
                }
            }
        }

        private static void Write(Stream s, string header, byte[] body)
        {
            byte[] h = Encoding.UTF8.GetBytes(header);
            s.Write(h, 0, h.Length);
            if (body != null) s.Write(body, 0, body.Length);
            s.Flush();
        }
    }
}
