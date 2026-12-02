## Yukkuri Studio 1.0.1

### 1.0.1 の変更
- 棒読みちゃんプラグインが読み込めない問題を修正（.NET Framework 3.5 / CLR 2.0 向けにビルド）
- プラグインの導入・更新時に旧バージョンを自動で削除
- 古いプラグインに接続したときに更新を案内
- 字幕のカラオケ表示を既定でオフ、魔理沙の字幕を黄色に
- Android 版の画面崩れ・戻るボタン・AI 通信などを修正


| ファイル | 対象 |
|---|---|
| `YukkuriStudio-Setup-1.0.1.exe` | Windows インストーラー（推奨） |
| `YukkuriStudio-1.0.1.msi` | Windows MSI |
| `YukkuriStudio-1.0.1.apk` | Android 8.0 以上 |

- 棒読みちゃん連携による本物のゆっくりボイス（設定 → 音声 →「棒読みちゃんにプラグインを導入」）
- YMM4 と同じ下部入力欄、音素口パク、禁則処理付き字幕、ラウドネス自動調整、BGM 自動ダッキング
- NVENC / QSV / AMF / AV1 / ProRes 書き出し、SRT・YouTube チャプター出力
- AI と作るモード（AI が YKScript を書き、アプリが検証・描画）

棒読みちゃん本体と AquesTalk は同梱していません。Android 版は内蔵音声または VOICEVOX を使用します。
