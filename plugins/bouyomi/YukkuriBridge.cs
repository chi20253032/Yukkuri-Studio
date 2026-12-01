// Standalone bridge (x86): YukkuriBridge.exe <BouyomiChan folder> [port]
// Started automatically by Yukkuri Studio when the plugin is not loaded.
using System;
using System.Threading;
using YukkuriStudio.Bouyomi;

public static class YukkuriBridgeMain
{
    public static int Main(string[] args)
    {
        if (args.Length < 1) { Console.Error.WriteLine("usage: YukkuriBridge.exe <BouyomiChan folder> [port]"); return 1; }
        int port = args.Length > 1 ? int.Parse(args[1]) : 50801;
        var s = new BridgeServer();
        s.Log = Console.WriteLine;
        s.LoadVoices(args[0]);
        if (s.VoiceCount == 0) Console.Error.WriteLine("warning: no AquesTalk voice found in " + args[0]);
        try { s.Start(port); }
        catch (Exception e) { Console.Error.WriteLine(e.Message); return 2; }
        new ManualResetEvent(false).WaitOne();
        return 0;
    }
}
