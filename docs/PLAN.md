# Yukkuri Studio 開発計画書

> ネイティブゆっくり実況動画制作アプリ（Windows → Android）
> UI: Compose Multiplatform + Material 3 Expressive / コア: Rust

---

## 0. 目標と成功基準

| 項目 | 基準 |
|---|---|
| 成果物 (Windows) | `YukkuriStudio-Setup-x.y.z.exe`（インストーラー。MSI/NSIS相当） |
| 成果物 (Android) | `YukkuriStudio-x.y.z.apk`（Windows版完成・納品後に着手） |
| 操作感 | YMM4同様、画面下部にセリフ入力欄。Enterで即タイムラインへ追加 |
| 音声 | 本物のゆっくりボイス（AquesTalk1 "f1/m1" 系＝霊夢/魔理沙の声） |
| 品質 | 4K/60fps・HDR非対応でもYMM4以上の画質、GPU合成、10bit中間処理 |
| AI共作 | 生成AIで動画を「生成」せず、AIが**台本・演出コード(DSL)**を書き、エンジンが描画 |
| テスト | Rust単体/結合テスト、Compose UIテスト、E2E（台本→MP4書き出し）をCIで自動実行 |

---

## 1. 重要な前提・リスク（最初に合意が必要）

1. **「本物のゆっくりボイス」= 棒読みちゃん連携（決定）**。
   - 棒読みちゃんに同梱の AquesTalk 音声を、Yukkuri Studio 専用プラグイン（`plugins/bouyomi`、C#/x86）経由で **WAV として取得**。
   - プラグイン未導入時は、同梱の `YukkuriBridge.exe` が棒読みちゃんフォルダの AquesTalk DLL を直接読み込み同じ声を提供。
   - 通信: TCP 127.0.0.1:50801、1 行 JSON リクエスト → JSON ヘッダ＋WAV。
   - 棒読みちゃん未起動時は内蔵フォルマント合成 / VOICEVOX にフォールバック。
2. **キャラクター素材**（霊夢・魔理沙の立ち絵）は二次創作ガイドラインに従い、**ユーザーが入手した素材（きつね式/nicotalk形式PSD・PNG）を読み込む**。デフォルトは自作オリジナル汎用キャラ。
3. **Windows exe のビルド**: 本環境はLinuxコンテナのため、Windows向けビルドは **GitHub Actions の `windows-latest` ランナー**で行い、成果物（インストーラーexe）をReleaseとして配布する。
4. 規模: YMM4は長年開発されたアプリ。「ほぼ全面で上回る」は段階的に達成する（下記マイルストーン）。一気に全実装を進めるが、各段階でビルド可能・テスト済みの状態を保つ。

---

## 2. アーキテクチャ

```
┌──────────────────────── Compose Multiplatform (Kotlin) ────────────────────────┐
│ ホーム画面 / 編集画面 / AI共作パネル / 設定   ← Material 3 Expressive         │
│ (androidx.compose.material3 1.4+ Expressive API: MotionScheme.expressive(),     │
│  ButtonGroup, FloatingToolbar, LoadingIndicator, SplitButton, 形状モーフ)       │
└───────────────▲──────────────────────────────────────────────────▲─────────────┘
                │ UniFFI 生成 Kotlin バインディング (JNA / JNI)    │ プレビューフレーム
┌───────────────┴────────────────────── Rust core (yukkuri-core) ──┴─────────────┐
│ project   : プロジェクトモデル(.ykproj = JSON+zstd), Undo/Redo(コマンド履歴)    │
│ timeline  : 多レイヤータイムライン, キーフレーム, イージング                    │
│ voice     : AquesTalk動的ロード / VOICEVOX HTTP / 内蔵合成, 読み辞書, 音素→口パク │
│ text      : 日本語かな変換(辞書+lindera形態素解析), アクセント, 字幕レイアウト    │
│ render    : wgpu GPU合成 (立ち絵・字幕・エフェクト・トランジション)              │
│ audio     : ミキサー, BGM/SE, ラウドネス正規化(-14 LUFS), ダッキング             │
│ export    : FFmpeg(同梱LGPLビルド) 経由 H.264/H.265/AV1/ProRes, NVENC/QSV/AMF   │
│ script    : AI共作用 DSL "YKScript" パーサ・検証・実行                          │
│ ai        : LLM クライアント (Claude API 等, APIキーはユーザー設定)              │
└─────────────────────────────────────────────────────────────────────────────────┘
```

- **言語境界**: UIロジック以外はすべてRust。Kotlin側は状態表示とイベント送信のみ（MVI）。
- **FFI**: Mozilla UniFFI（Windows=JNA経由でDLL、Android=`.so`）。同一Rustコードを両OSで共有。
- **プレビュー**: Rustがwgpuでオフスクリーン描画 → RGBAバッファ共有 → Compose `ImageBitmap`。再生は音声クロック同期。

### リポジトリ構成
```
/core            Rust workspace (yukkuri-core, yukkuri-ffi, yukkuri-cli)
/app/shared      Compose Multiplatform 共通UI
/app/desktop     Windows エントリ (jpackage + WiX/NSIS でインストーラー)
/app/android     Android エントリ (APK)
/assets          オリジナル既定キャラ・フォント(OFL)・SE
/docs            計画書・ユーザーガイド・YKScript仕様
/.github/workflows  CI (test / windows-installer / android-apk)
```

---

## 3. 画面構成

### 3.1 ホーム画面
- ヒーロー領域：「新規プロジェクト」「AIと作る」大型Expressiveボタン（形状モーフ）
- 最近のプロジェクト（サムネイル付きグリッド、ピン留め、検索）
- テンプレート（解説動画 / ゲーム実況 / ショート縦型 / 雑談）
- キャラクター・音声エンジン状態チップ（AquesTalk 検出済/未設定）

### 3.2 編集画面（YMM4準拠＋強化）
```
┌──────────────┬──────────────────────────────┬──────────────┐
│ 素材/キャラ  │        プレビュー(GPU)        │ プロパティ   │
│ ブラウザ     │   ▶ ⏸ 再生・フレーム送り      │ インスペクタ │
├──────────────┴──────────────────────────────┴──────────────┤
│ タイムライン（多レイヤー, 波形, キーフレーム, マグネット）   │
├─────────────────────────────────────────────────────────────┤
│ [霊夢▼][表情▼] セリフ入力欄 ………………………  [▶試聴][追加⏎] │ ← 下部入力欄
└─────────────────────────────────────────────────────────────┘
```
- 下部入力欄: キャラ切替（Tab / Ctrl+数字）、表情・声質（速度/高さ/抑揚）即時指定、
  Enterで追加、Shift+Enterで改行、読み修正 `{漢字|かんじ}` 記法、試聴は即時合成。
- Android版は入力欄を下部固定・タイムラインはボトムシート化。

### 3.3 AI共作モード（編集画面のサイドパネル/専用画面）
- チャットで「〇〇の解説動画を5分で」→ AIが **YKScript** を出力 → 差分プレビュー → 承認で適用。
- AIは動画を生成しない。**台本・キャラ割当・表情・演出・字幕強調・BGM指定をコードとして書く**。
- 既存タイムラインを YKScript にシリアライズして AI に渡し、部分修正（「ここをテンポ良く」）も可能。
- 検証器: 型チェック・存在しない素材参照の検出 → エラーをAIへ自動フィードバックして再生成。

```ykscript
scene "導入" bgm "assets/bgm/calm.ogg" volume 0.3 {
  reimu(happy)   "ゆっくり霊夢よ。"
  marisa(smug, speed=110) "今日は{量子|りょうし}コンピュータを解説するぜ！"
  @emphasize "量子コンピュータ" style=pop
  transition slide_left 0.4s
}
```

---

## 4. YMM4を上回るポイント（機能比較目標）

| 分野 | YMM4 | Yukkuri Studio |
|---|---|---|
| 描画 | CPU/Direct2D中心 | wgpu GPU合成, 10bit中間, リアルタイム4Kプレビュー |
| 書き出し | FFmpeg | HWエンコード(NVENC/QSV/AMF), AV1, 並列セグメントエンコード |
| 口パク | 音量ベース | **音素ベース口パク**（AquesTalk音記号から母音タイミング算出）+ 目パチ自然揺らぎ |
| 字幕 | 標準 | 自動改行（禁則処理）, 文節単位カラオケ表示, 強調語自動検出 |
| 音声 | 良好 | ラウドネス自動正規化, 自動ダッキング, ノイズ無しのクロスフェード |
| 読み | 辞書 | 形態素解析＋ユーザー辞書＋AI読み推定（任意） |
| 編集 | 高機能 | 無制限Undo, 自動保存/クラッシュ復旧, コマンドパレット, 一括置換 |
| AI | なし | **AI共作（コード式）**, 台本→動画の自動組み立て |
| UI | WPF | Material 3 Expressive, ダーク/ライト/ダイナミックカラー |
| 対応OS | Windows | Windows + Android（プロジェクト互換） |
| 形式 | - | 縦型ショート自動レイアウト, YouTubeチャプター自動出力, SRT/ASS書き出し |

---

## 5. マイルストーン

| # | 内容 | 完了条件 |
|---|---|---|
| M0 | リポジトリ骨格, Rust workspace, CMP雛形, CI | 空アプリがWindows/CIでビルド |
| M1 | Rustコア: プロジェクトモデル, タイムライン, Undo, 保存 | 単体テスト緑 |
| M2 | 音声: AquesTalk動的ロード, VOICEVOX連携, 内蔵合成, かな変換 | WAV生成テスト緑 |
| M3 | 描画: wgpu合成, 立ち絵(PSD/PNG), 口パク/目パチ, 字幕 | ゴールデン画像テスト緑 |
| M4 | 書き出し: FFmpeg連携, HWエンコード, 音声ミックス | 台本→MP4 E2Eテスト緑 |
| M5 | UI: ホーム/編集画面, 下部入力欄, タイムライン, Expressive | Compose UIテスト緑 |
| M6 | AI共作: YKScript仕様/パーサ/検証, LLM連携, 差分適用 | パーサ・往復変換テスト緑 |
| M7 | 仕上げ: 設定, 辞書, テンプレ, ローカライズ, パフォーマンス | 手動チェックリスト完了 |
| M8 | **Windowsインストーラーexe作成・納品**（GitHub Release） | exeがクリーンWindowsでインストール・起動・書き出し成功 |
| M9 | Android移植: NDKでRustビルド, レイアウト調整, MediaCodec書き出し | **APK納品** |

---

## 6. テスト戦略
- **Rust**: `cargo test`（モデル, かな変換, YKScript, ミキサー）, `insta` スナップショット, 描画はゴールデン画像比較（許容差あり）。
- **FFI**: Kotlin↔Rust 往復テスト。
- **UI**: Compose Desktop UI Test（下部入力欄でEnter→タイムラインに1行追加 等）。
- **E2E**: CLI `yukkuri-cli render sample.ykscript -o out.mp4` → ffprobeで長さ/解像度/音声トラック検証。
- **CI**: GitHub Actions（ubuntu: テスト, windows-latest: インストーラー生成, ubuntu+NDK: APK）。
- AquesTalkは有償DLLのためCIではモックDLL/内蔵合成で代替テスト。

---

## 7. 決定事項
1. 音声: 棒読みちゃんプラグイン方式
2. AI: Claude API（ユーザーの API キー）
3. 配布: GitHub Actions (windows-latest) でインストーラーを作成し Releases で配布

## 8. 当初の確認事項（解決済み）
1. AquesTalk の扱い: **ユーザー持ち込みDLL方式**でよいか（同梱にはライセンス購入が必要）。
2. AI共作のLLM: Claude API（ユーザーのAPIキー入力）を既定にしてよいか。
3. インストーラー生成をGitHub Actions（Windowsランナー）で行い、Releaseから配布する方式でよいか。

この計画で承認いただければ、M0から順に実装を開始します。
