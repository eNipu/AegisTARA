# Demo: Midnight at the Museum

A 15-minute live demo on a product that is not a vehicle. The app carries the
whole project in English and Japanese, works without a network or a license,
and forgets every change when it is closed, so you can try everything.

**The story in three sentences.** The Comet Crown is 400 years old, on loan, and
about to be shown in a connected display case. A crew called the Magpies has
three weeks to get it. The analysis asks: how could they, and what stops them?

The company, the museum, the crown and the crew are invented.

## Before you start

- Start AegisTARA in the language of your audience and choose **Open the demo**.
- `Cmd/Ctrl+K` opens **Go to anything**. Type an ID such as `T09` or `AT00` to jump.
- To start again, close the app and open the demo again.

## Act 1: The case (2 minutes)

| Do | Say |
|---|---|
| Stay on **Overview**. | "Twelve ways to hurt this museum. Before any work, four are critical and five are high." |
| Open **Project definition → Item definition**. | "This is the product: the glass case, the museum around it, and the maker's cloud. Every frame is a line of trust. Every arrow that crosses one is an invitation." |
| Open **Harms**. | "The theft is the obvious one. But look at D02: damp air. Nobody breaks any glass, the crown just cracks slowly." |

## Act 2: The crew (4 minutes)

| Do | Say |
|---|---|
| Open **Misuse cases**. | "Meet the Magpies. The guest who never orders. The case from the auction. The helpful guard. Remember the guard." |
| Open **Threat scenarios** and select `T03`. | "They bought a scratched case online for 240 euros. Today all cases of one tour share a key. One old case opens ten." |
| Open its attack tree, `AT03`. | "Two ways to the key. The quick one needs a cable. The slow one needs a laboratory." |
| Open `AT00`. | "Three ways to send a false unlock command. The thick line is the easiest one that is left. The greyed way at the bottom waits for Act 4." |

**Ask the audience:** "Which way would you take?" Then select that step. The
panel on the right says how hard it is and what makes it harder.

## Act 3: Three weeks of work (3 minutes)

| Do | Say |
|---|---|
| Open **Security controls**. | "Two were in the product already. Sixteen are planned for the three weeks. Two are kept in reserve." |
| Open **Risk treatment** and scroll right to the two risk columns. | "Before and after. Nothing critical, nothing high." |
| Select `T11`, *The lid moves while hands are inside*. | "Not every answer is more technology. Here the maker removed remote closing. What is not there cannot be attacked." |
| Select `T06`, the guard rota. | "And this one is accepted, in writing, by name, because knowing the hour opens nothing." |

## Act 4: The twist (4 minutes)

Run **What if** from **Go to anything**.

1. "Everything we saw rests on one sentence: *the night guards can be trusted*."
   Set `AS00` to **Does not hold**. Two threats jump to **Critical**: the alarm
   never reaches the desk (`T01`), and the emergency key opens the case (`T09`).
   "No hacking. Somebody paid a guard's debts."
2. "What now? A better lock? The guard has the key."
   Scroll down and set `SC19` *The emergency key needs two people* to **Planned**.
   Both are back to **Medium**.
3. Choose **Discard**. "Nothing was changed yet. That was only a question."

If there is time, play the second one. The tour manager calls: the couriers need
Bluetooth keys. Set `CF00` *Touring mode* to **Present**. The forged unlock
command (`T00`) becomes **Critical** through the way that was grey in Act 2.
Set `SC18` *Courier key paired at the museum* to **Planned**, and it is
**Medium** again.

## Act 5: The evidence (2 minutes)

| Do | Say |
|---|---|
| Select `T00` and read **Explain why**. | "Every number has a reason, and the reason is one click away." |
| Open **Traceability**. | "From the harm to the test that proves the answer." |
| Open **Reports**. | "This is what the auditor gets. Same project, other language: one switch." |

To export a file, first save the demo to a folder with **Save as**.

**Last line:** "The Magpies read our analysis too. They took the exhibition
off their list."

## Questions you may get

- **"We do not build museum cases."** Choose **New workspace**: the same app works
  with ISO/SAE 21434 and UN R155, the EU Cyber Resilience Act, or STRIDE for
  services and cloud. The words, the scales and the risk matrix come from the
  chosen method.
- **"Where do the ratings come from?"** From the people who do the analysis.
  The app combines them by the rules of the method and shows how.
- **"Does it prove that we comply?"** No. It keeps the analysis complete,
  consistent and traceable. The judgement stays with you and your assessor.

---

# デモ：真夜中の美術館

車両ではない製品を使った、15分の実演です。プロジェクトは日英両方でアプリに入っており、
ネットワークもライセンスも不要です。アプリを閉じると変更はすべて消えるので、自由に操作できます。

**物語を3文で。** 400年前の「彗星の冠」が借用され、ネットワーク接続型の展示ケースで公開されます。
「マグパイ」と名乗る一味には、冠を手に入れるための3週間があります。
この分析が問うのは「どうやって盗むのか、それを何が止めるのか」です。

会社、美術館、冠、一味はすべて架空です。

## 準備

- 聴衆の言語でAegisTARAを起動し、**デモを開く**を選びます。
- `Cmd/Ctrl+K`で検索を開き、`T09`や`AT00`などのIDを入力すると移動できます。
- 最初からやり直すには、アプリを閉じてもう一度デモを開きます。

## 第1幕：展示ケース（2分）

- **概要**：「この美術館に害を与える方法は12通り。対策前は、重大が4件、高が5件です。」
- **アイテム定義**：「ガラスケース、美術館、メーカーのクラウド。枠は信頼の境目です。枠をまたぐ矢印は、どれも招待状になります。」
- **被害**：「盗難は誰でも思いつきます。では、湿気はどうでしょう。ガラスを割らなくても、冠は少しずつひび割れます。」

## 第2幕：一味（4分）

- **ミスユースケース**：「何も注文しない客。オークションのケース。親切な警備員。この警備員を覚えておいてください。」
- **脅威シナリオ**の`T03`と、そのツリー`AT03`：「一味は傷のあるケースを240ユーロで落札しました。今は巡回展の全ケースが同じ鍵を使っています。古い1台で10台が開きます。」
- `AT00`：「偽の解錠コマンドを送る道は3つ。太い線は、残っている中で最も簡単な道です。一番下の灰色の道は、第4幕まで待ちます。」

**聴衆への問い：**「皆さんなら、どの道を選びますか。」選ばれたステップをクリックします。

## 第3幕：3週間の対策（3分）

- **セキュリティ対策**：「2つは搭載済み、16は3週間で実施、2つは予備です。」
- **リスク対応**：「対策前と対策後です。重大も高もなくなりました。」
- `T11`：「答えは技術を足すことだけではありません。遠隔で閉じる機能を外しました。存在しないものは攻撃できません。」
- `T06`：「これは、時間がわかっても何も開かないため、記録を残して受容しました。」

## 第4幕：どんでん返し（4分）

**What-if プレビュー**を開きます。

1. 「ここまでのすべては、『夜間警備員は信頼できる』という一文に支えられています。」
   `AS00`を**成り立たない**にします。`T01`と`T09`が**重大**になります。
   「ハッキングは不要です。誰かが警備員の借金を払いました。」
2. `SC19`「非常用の鍵は二人で使用」を**計画中**にします。両方とも**中**に戻ります。
3. **破棄**を選びます。「まだ何も変更していません。問いかけただけです。」

時間があれば：`CF00`「巡回モード」を**あり**にすると`T00`が**重大**になり、
`SC18`「美術館でペアリングする輸送用キー」を**計画中**にすると**中**に戻ります。

## 第5幕：証拠（2分）

- `T00`の**算出根拠**：「すべての数字に理由があり、1クリックで見られます。」
- **トレーサビリティ**：「被害から、答えを証明する試験までつながっています。」
- **レポート**：「監査人に渡すものです。言語も切り替えられます。」

ファイルに出力するには、先に**名前を付けて保存**でフォルダーに保存します。

**最後の一言：**「マグパイもこの分析を読みました。そして、この展覧会を予定から外しました。」
