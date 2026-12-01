// BouyomiChan plugin: put Plugin_YukkuriStudio.dll into the BouyomiChan folder and enable it
// in the plugin tab. While enabled, Yukkuri Studio can synthesize with BouyomiChan's voices.
using System;
using FNF.BouyomiChanApp;
using FNF.XmlSerializerSetting;
using YukkuriStudio.Bouyomi;

public class Plugin_YukkuriStudio : IPlugin
{
    private BridgeServer server;

    public string Name { get { return "Yukkuri Studio 連携"; } }
    public string Version { get { return BridgeServer.Version; } }
    public string Caption { get { return "Yukkuri Studio に AquesTalk の音声(WAV)を提供します (127.0.0.1:50801)"; } }
    public ISettingFormData SettingFormData { get { return null; } }

    public void Begin()
    {
        server = new BridgeServer();
        server.LoadVoices(AppDomain.CurrentDomain.BaseDirectory);
        server.Start(50801);
    }

    public void End()
    {
        if (server != null) server.Stop();
    }
}
