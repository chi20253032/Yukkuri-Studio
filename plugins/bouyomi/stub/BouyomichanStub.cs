// Compile-time stand-in for Bouyomichan.exe (used only when the real one cannot be downloaded in CI).
// The assembly is named "Bouyomichan" so that the plugin binds to the real program at runtime.
namespace FNF.XmlSerializerSetting { public interface ISettingFormData { } }
namespace FNF.BouyomiChanApp
{
    public interface IPlugin
    {
        string Name { get; }
        string Version { get; }
        string Caption { get; }
        FNF.XmlSerializerSetting.ISettingFormData SettingFormData { get; }
        void Begin();
        void End();
    }
}
