# Yukkuri Studio

ゆっくり実況・解説動画を作るためのネイティブアプリです（Windows / Android）。

- **UI**: Compose Multiplatform と Material 3 Expressive（`MaterialExpressiveTheme`、`MotionScheme.expressive()`、FloatingToolbar、ButtonGroup、LoadingIndicator、Wavy Progress、MaterialShapes を使用）
- **コア（UI 以外のすべて）**: Rust の `yukkuri-core`。音声合成・読み変換・口パク・レンダリング・ミキサー・書き出し・YKScript・AI 連携を担当します。
- **ゆっくりボイス**: 棒読みちゃんに入っている本物の AquesTalk の声を、専用プラグインを通して WAV で受け取ります。
- **AI と作るモード**: AI（Claude）が台本と演出を **YKScript というコード**で書き、アプリがそれを検証・描画します。動画そのものを AI が生成するわけではありません。

## インストール（Windows）

1. [Releases](../../releases) から `YukkuriStudio-Setup-x.y.z.exe` をダウンロードして実行します。MSI 版もあります。
2. 棒読みちゃんを用意します（ユーザー自身で入手してください）。
3. Yukkuri Studio の **設定 → 音声 → 「棒読みちゃんにプラグインを導入」** を押し、棒読みちゃんのフォルダを選びます。
4. 棒読みちゃんを再起動し、プラグインタブで **「Yukkuri Studio 連携」** を有効にします。
   - プラグインを使わなくても、設定で棒読みちゃんのフォルダを指定しておけば、同梱のブリッジ（`YukkuriBridge.exe`）が自動で起動して同じ声を使えます。
5. ホーム画面右上の表示が「ゆっくりボイス: 接続中」になれば準備完了です。

> AquesTalk の利用条件（特に収益化する動画での商用利用）は、利用者ご自身で株式会社アクエストの規約をご確認ください。
> 棒読みちゃんに接続できない場合は、内蔵のフォルマント音声で仮に合成します。この挙動は設定で切り替えられます。VOICEVOX にも対応しています。

## 使い方

| 操作 | キー |
|---|---|
| 下の入力欄にセリフを打ってタイムラインに追加 | Enter |
| 話者を切り替える | Tab / Shift+Tab / Ctrl+1〜9 |
| 読みを指定する | `{霊夢|れいむ}` のように書く |
| 再生 / 停止 | F5 / Ctrl+Space |
| 元に戻す / やり直す | Ctrl+Z / Ctrl+Y |
| 保存 / 名前を付けて保存 | Ctrl+S / Ctrl+Shift+S |
| 書き出し | Ctrl+E |
| 一括置換 | Ctrl+H |
| やりたいことを検索 | Ctrl+K |
| 台本ビュー | Ctrl+B |
| ショートカットの一覧と変更 | F1 |

- **AI と作る**: エディタ右上の ✨ ボタン、またはホームの「AIと作る」から開きます。設定 → AI で Anthropic の API キーを入力してください。AI が書いた YKScript は自動で検証されます。エラーがあれば最大 3 回まで AI に自動で直させ、検証を通ったものだけを「プロジェクトに適用」できます。適用は Ctrl+Z で元に戻せます。
- **YKScript エディタ**（`</>` ボタン）: 現在のプロジェクトをコードとして直接編集できます。仕様は [docs/YKSCRIPT.md](docs/YKSCRIPT.md) を参照してください。
- **立ち絵**: キャラクター編集で画像フォルダを指定できます（`base.png`、`eyes_open.png`、`eyes_closed.png`、`mouth_a/i/u/e/o/n.png`）。表情ごとの差分は `happy/` などのサブフォルダに置きます。

## 3.0 の新機能

- AI 監督（一本まるごと演出、理由付き変更カード、冒頭・オチの3案、レビュー）
- 感情の声、アクセント編集、音の加工、内蔵の効果音と BGM、マイク録音（Windows）
- トラックのロック・ミュート・ソロ、グループ、マーカー、履歴、ミニマップ、波形
- 台本ビュー、台本チェック、テキスト・CSV・SRT の取り込み、コマンド検索
- 図解パーツ、場面転換とエフェクトの追加、切り抜き、背景の透明化
- 範囲・GIF・音声だけの書き出し、投稿用の一括書き出し、素材ごとの保存（.ykpack）

## 1.1 の新機能

- 動画クリップ（`@video`）、画面録画（GPU キャプチャ・ハードウェアエンコード・リプレイバッファ・ショートカット）
- GPU 自動検出（書き出しの色変換を GPU で実行、ハードウェアエンコーダー自動選択）
- 字幕デザインプリセット・二重縁・影・ルビ・フォント選択、立ち絵の非表示（`@hide` / `@show`）
- AI の部分修正・長尺の段階生成・推敲・差分表示、素材ファイルの自動提案
- ファイル処理の強化（自動バックアップ、相対パス保存、見つからないファイルの再リンク）、Windows 標準のファイル選択画面

## YMM4 と比べて強化した点

| 分野 | Yukkuri Studio |
|---|---|
| 口パク | 音量だけでなく **音素（母音）ごと** に口の形を変える。まばたきは不規則な自然周期 |
| 字幕 | 禁則処理付きで行の長さを揃えて自動改行、読み上げに合わせたカラオケ表示、強調語のハイライト、話者名タグ |
| 音声 | ITU-R BS.1770 準拠のラウドネス正規化（既定 -14 LUFS）、会話中の BGM 自動ダッキング、ソフトリミッター、話者ごとの定位 |
| 読み | IPADIC 形態素解析、数字・英字の読み上げ、ユーザー辞書、`{表記|読み}` によるインライン指定 |
| 書き出し | NVENC・QSV・AMF・AV1・HEVC 10bit・ProRes、マルチスレッドでのフレーム描画、SRT 字幕と YouTube チャプターの自動出力 |
| 編集 | 無制限に近い Undo/Redo、自動保存、一括置換、セリフの挿入・削除時にリップル編集、テンプレート（解説・ゲーム実況・縦型ショート・雑談） |
| AI | コード方式の AI 共作。台本を自動で検証し、エラーは AI に自動修正させる |
| 対応環境 | Windows と Android（Android 版は今後対応） |

## 開発

```
core/                 Rust ワークスペース（yukkuri-core: cdylib + rlib、yukkuri-cli）
app/                  Compose Multiplatform（composeApp: commonMain / desktopMain）
plugins/bouyomi/      棒読みちゃんプラグインとブリッジ（C#、.NET Framework、x86）
docs/                 計画書と YKScript 仕様
.github/workflows/    CI（Rust テスト、E2E 書き出し、Windows インストーラー作成、Release への公開）
```

Rust のテストと、CLI での書き出し:

```bash
cd core && cargo test
```

```bash
cd core && cargo run --release -p yukkuri-cli -- render ../samples/quantum.ykscript -o out.mp4
```

デスクトップ版の実行（先に Rust の DLL をビルドしておきます）:

```bash
cd app && YK_CORE_LIB=../core/target/release/libyukkuri_core.so gradle :composeApp:run
```

## ライセンス

MIT。同梱の FFmpeg は GPL、M PLUS Rounded 1c は OFL です。AquesTalk と棒読みちゃんは同梱しておらず、それぞれの作者の規約に従います。
