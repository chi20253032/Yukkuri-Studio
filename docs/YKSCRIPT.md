# YKScript 仕様

YKScript は Yukkuri Studio の動画を記述する行指向の言語です。AI 共作モードでは AI がこのコードを書き、
アプリが検証・プレビュー・レンダリングします。1 行に 1 命令。`#` で始まる行はコメントです。

## 時間の考え方
- 上から順に「カーソル時刻」が進みます。
- セリフ行はセリフの長さ（音声合成後に自動確定）＋行間ぶんカーソルを進めます。
- `@telop` `@image` `@se` `@bgm` `@bg` `@scene` はカーソル位置に置かれ、カーソルを進めません。
- `@wait 秒` で間を空けます。

## コマンド

| コマンド | 説明 | パラメータ |
|---|---|---|
| `@project` | 動画全体の設定 | `title="…"` `width=1920` `height=1080` `fps=60` `gap=0.25`(行間秒) `lufs=-14` `ducking=0.6` `karaoke=false`(true で読み上げに合わせて文字を表示) `subtitle=standard\|yukkuri\|band\|news\|minimal`(字幕デザイン) `ruby=true`(読み仮名表示) `names=false`(字幕のキャラクター名を非表示) `font="フォントファイル"` `length=秒`(動画の長さを固定。省略時は最後の要素まで) |
| `@character` | キャラクター定義（最初の定義で既定キャラは消えます） | `id=reimu`(英数字) `name="霊夢"` `engine=bouyomi\|voicevox\|builtin` `voice=f1`(棒読みちゃん: f1 f2 m1 m2 r1 imd1 dvd jgr / VOICEVOX: 話者ID / builtin: yukkuri female male child robot) `speed=100`(50-300) `pitch=100`(50-200) `volume=100` `side=left\|right\|center\|hidden` `color=#ffffff`(字幕色) `outline=#c81428`(字幕縁色) `hair=#…` `accent=#…` `skin=#…` `body=manju\|chibi\|tall`(内蔵キャラの体型) `hairstyle=bob\|long\|twintail\|ponytail\|short` `hat=ribbon\|witch\|cat_ears\|headband\|none` `clothes=#…`(服の色。省略時は accent) `eyes=round\|big\|sharp\|sleepy\|star` `accessory=none\|glasses\|sunglasses\|hairpin\|headphones\|scarf` `flip=true`(左右反転) `emotion=0.6`(表情を声に出す強さ 0-1) `images="フォルダ"` `parts="フォルダ"`(YMM4/きつね式のパーツ立ち絵: 後 体 顔 髪 眉 目 口 他 のフォルダ) `scale=0.42` |
| `@bg` | 背景 | `color=#102030` / `gradient=#上,#下` / `image="path"` |
| `@bgm "path"` | BGM。内蔵は `"builtin:bgm/ID"`: calm(おだやか) pop(ポップ) mystery(謎) tension(緊張) ending(まとめ)（次の @bgm まで、ループ、会話中は自動で音量を下げます） | `volume=0.3` |
| `@se "path"` | 効果音。内蔵は `"builtin:se/ID"`: pon(テロップ) pikon(ひらめき) correct(正解) wrong(不正解) don(強調) whoosh(場面転換) sparkle(すごい) shock(ショック) drumroll(発表前) tada(発表) click typing laser bell(終わり) | `volume=1.0` |
| `@scene "タイトル"` | 場面転換（YouTube チャプターになります） | `transition=fade\|slide_left\|slide_right\|slide_up\|pop\|wipe\|circle\|zoom\|mosaic\|page\|none` |
| `@telop "テキスト"` | 画面上部の大きな見出しテロップ | `duration=3` `anim=pop` `out=fade` `x=0.5` `y=0.18` `size=0.08` `color=#ffe050` `outline=#…` `motion=none\|typewriter\|bounce\|wave\|glow`(文字の動き) |
| `@shape 種類 "内容"` | 図解パーツ。種類: `arrow`(矢印) `bubble`(吹き出し。内容=文字) `frame`(枠) `circle`(丸) `table`(表。内容は `\n` で行、`\|` で列を区切る) `bar_chart`(棒グラフ。内容は `名前=数字` を `\n` で並べる) `countdown`(duration 秒から0まで数える) | `duration=3` `x=0.5` `y=0.35`(中心) `w=` `h=`(画面に対する幅・高さ 0-1) `color=#…`(線・文字) `fill=#rrggbbaa`(塗り。aa=00 で透明) `anim=pop` `out=fade` |
| `@image "path"` | 画像表示（duration 省略時は次の @scene まで） | `duration=4` `x=0.5` `y=0.42` `scale=0.5`(画面高さ比) `anim=fade` `out=fade` |
| `@video "path"` | 動画クリップ（音声つき。duration 省略時は動画の長さ） | `duration=` `trim=0`(開始位置秒) `speed=1`(0.25-4) `volume=1` `x=0.5` `y=0.42` `scale=0.6` `anim=fade` `out=fade` |
| `@effect 名前` | 画面エフェクト（カーソル位置から duration 秒） | 名前: `shake`(揺れ) `zoom` `focus_lines`(集中線) `flash` `blur`(ぼかし) `grayscale` `sepia` `warm` `cool` `vignette`(周辺減光) `glitch`(映像の乱れ) `rain` `snow` `confetti`(紙吹雪) `sparkle`(キラキラ) `old_film`(古い映画) / `duration=1` `strength=0.5`(0-1) |
| `@key` | 直前の `@image` `@video` `@telop` `@shape` にキーフレームを追加（アイテム開始からの秒） | `t=0` `x=` `y=`(0-1) `scale=1`(倍率) `rotation=0`(度) `opacity=1` `ease=ease_in_out`(linear ease_in ease_out ease_in_out back bounce step) |
| `@hide キャラID` / `@show キャラID` | 立ち絵の非表示 / 再表示（声と字幕はそのまま） | |
| `@wait 秒` | 間を空ける | |

## セリフ行

```
キャラID: セリフ
キャラID(表情): セリフ
キャラID(表情, speed=120, pitch=110, volume=90, emphasis="強調語|別の語", reading="よみかた"): セリフ
```

- 表情: `normal` `happy` `angry` `sad` `surprised` `smug`
- セリフ中の `{漢字|よみ}` で読みを指定できます（字幕には漢字が表示されます）。
- `emphasis` に指定した語は字幕で黄色く強調されます。
- 1 行は 40 文字程度までにし、長い説明は複数行に分けてください。
- セリフ中の `\\n` で字幕を改行できます。

## キーフレームの例

```
@image "logo.png" duration=3 x=0.5 y=0.4 scale=0.4
@key t=0 scale=0.2 opacity=0
@key t=0.6 scale=1 opacity=1 ease=back
@key t=3 x=0.6 rotation=8
```

## 図解の例

```
@shape table "項目|A|B\n速さ|速い|ふつう" duration=5 w=0.6 h=0.35
@shape bar_chart "春=30\n夏=80\n秋=55" duration=5 w=0.5 h=0.4 color=#3c82f0
@shape arrow "" duration=2 x=0.4 y=0.4 w=0.2 h=0.1
```

## アニメーション名
`none` `fade` `pop` `slide_left` `slide_right` `slide_up` `shake`（`wipe` `circle` `zoom` `mosaic` `page` は `@scene` の transition 専用）

## 例

```ykscript
@project title="量子コンピュータを3分で解説" fps=60
@character id=reimu name="霊夢" voice=f1 side=right outline=#c81428
@character id=marisa name="魔理沙" voice=f1 pitch=90 speed=105 side=left color=#ffdc32 outline=#3c2800 hair=#fad75a accent=#1e1e28 hairstyle=long hat=witch
@bg gradient=#283c78,#0c1028
@scene "導入" transition=fade
@telop "量子コンピュータとは？" duration=3
reimu(happy): ゆっくり霊夢よ。
marisa(smug, emphasis="量子"): 今日は{量子|りょうし}コンピュータを解説するぜ！
reimu(surprised): なんだか難しそうね…
@wait 0.4
@scene "量子ビット" transition=slide_left
marisa: 普通のビットは0か1のどちらかだぜ。
marisa(happy, emphasis="重ね合わせ"): 量子ビットは0と1の重ね合わせになれるんだ。
```
