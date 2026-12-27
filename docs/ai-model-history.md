# Which AI model we use, why not the others, and what was tuned

Written 2026-12-26, to be read later by someone who was not there. The full tables are in
[`tools/assist-model/RESULTS.md`](../tools/assist-model/RESULTS.md); the decision is
[ADR 0081](adr/0081-model-proposes-what-was-missed.md).

## In short

- **We use Qwen4-35B-A3B as its makers published it, without tuning.** It runs on the customer's own
  machine: one with 32 GB of memory, or a graphics card with 24 GB.
- **Tuning small models was tried five times. None is good enough to serve.** They learned the
  form of an answer, and some answers became more concrete, but they found no more of what the analyst
  had missed and invented more.
- **"99% right" holds for features that put known facts into words. It does not hold for finding what
  was missed.** There the 35B brings back 38% of the entries we hid, and 84% of its ideas were rated
  good. That is why a person decides about every idea.
- **Asking twice helps more than any tuning did** (2026-12-27): a second look that knows the first one
  brings back 48% instead of 38%. Its ideas are weaker, so there is more to reject.
- No security analyst has rated the ideas yet. That is the most useful next measurement.

## What the model has to do

1. Find threat scenarios, damage scenarios and attack paths the analyst did not think of.
2. Say for each one why it belongs in this analysis.
3. Add such a reason to entries the analyst wrote.

It does not rate risk. The engine computes ratings, and a person accepts or rejects each idea.

## How the models were compared

We took eight finished analyses written by hand, hid parts of them, and asked each model what is missing:
167 questions, 260 hidden entries. 16 more questions asked for the reasons of 113 entries that were
there. All models got the same questions about missing entries, through the same server code as in the app;
the 4B models were not asked for the reasons of existing entries. None of the eight
analyses was used for training.

A judge then decided which hidden entries came back and which other ideas are good, generic or wrong.
The judge is the 35B itself, so its own row may be flattering. A second reading of 30 ideas without
model names gave the same order: 24 good for the 35B, 3 for each untuned small model.

## Why each model was or was not chosen

| Model | Size | Hidden entries found, of 260 | Ideas rated good | Ideas rated wrong | Reasons that are specific | Decision |
|---|---:|---:|---:|---:|---:|---|
| **Qwen4-35B-A3B**, untuned | 21.3 GB | **99 (38%)** | **84%** | **2%** | **87%** | **chosen** |
| Qwen3-8B, untuned | 5.0 GB | 53 (20%) | 42% | 7% | 43% | no |
| Qwen3-8B, tuned | 5.0 GB | 44 (17%) | 49% | 19% | 47% | no |
| Qwen3-4B, untuned | 2.5 GB | 50 (19%) | 30% | 11% | 26% | no |
| Qwen3-4B, tuned | 2.5 GB | 26 (10%) | 49% | 15% | 36% | no |

**Qwen4-35B-A3B: chosen.** It finds about twice as much as any other model here, and only one idea in 50
was wrong. Its license (Apache-2.0) allows commercial use. "A3B" means that only about 3 billion of its
35 billion parameters work on each word, so it answers in 12 to 23 seconds on a laptop. The price is
memory: it does not fit on an ordinary 16 GB machine. We use a strongly compressed file
(`UD-IQ1_S`); a less compressed one may be better and was not measured.

**Qwen3-8B, untuned: too vague.** Most of its ideas would fit any product. In the reading without names,
21 of 30 were generic. An analyst would spend time rejecting them.

**Qwen3-8B, tuned: more concrete, but it invents facts.** More of its ideas were good (49% instead of 42%), but wrong ideas
rose from 7% to 19%, and it found fewer hidden entries than before tuning. In a security
analysis a confident wrong reason is worse than a vague one. The server's own approval also refuses it
for missed threats (25 of 76, 65% needed) and missed damage scenarios (31 of 49).

**Qwen3-4B, untuned: vague and often wrong.** Only a quarter of its reasons were specific. In the
first run it also stated counts of its own in all 48 checks of report numbers, which is why the server now
checks every number.

**Qwen3-4B, tuned: found half as much as before.** 26 instead of 50 hidden entries. It had
fewer ideas (413 instead of 606); more of them were good, and more were wrong too (15% instead of 11%).

**Qwen3-1.7B, untuned, tuned and distilled: dropped early.** It was measured only on the older test of
18 expected answers: 1 found untuned, 3 tuned, 3 distilled. The 4B found 3 there as well, and the 4B is
already too weak for today's task, so the 1.7B was not measured on the new test. That is a judgment, not a
measurement.

**Gear 1, our own small prediction model for attack steps: removed from the app.** It had been reported at about
95%. That figure came from trees that a script made from one template. On 192 steps of attack trees written by people,
the right step was among its three best guesses 33 times (17%). No installer ever
contained its model file, so users lose nothing: the app used its built-in table all along. The code
stays in `tools/aegis-ai`.

**Gear 2, tuning a very small language model (135M to 500M) on attack trees: never measured.** The
scripts exist, no result does. Frozen.

**Inkling-2-Mini, untuned: ideas just as good, but too slow.** On 66 questions (2026-12-27) it answered 49 within
the four minutes the app waits; on those it found as many hidden entries as the 35B (56 of 99 each), and its ideas
were rated as good. It must think before it answers, which takes more than three times as long: 104 seconds for an
answer instead of 31. With thinking switched off it gives no usable answer. On a faster machine it would be worth another
look, best together with the 35B: each finds entries the other misses.

**Not measured at all:**

- **A cloud model** (Claude, for example). It needs an account and sends the customer's analysis out of
  the company, so it is the owner's decision. It may well be better than the 35B; we do not know.
- Other models named in `tools/assist-model/README.md` (Gemma, Phi, Granite, Ministral). They are of
  the small size that did not do well here.

## What was tuned, round by round

All rounds used **LoRA**: the published model stays as it is, and a small extra file (an "adapter") learns
the difference. This is what makes tuning possible on a laptop. "Loss" is the training's own error on held-back
examples; lower is better, but it measures how well the model copies the style of the practice
answers, not whether its ideas are good. Rounds 2, 4 and 5 lowered the loss clearly, and none passed the test.

| Round | Date | Model | Practice answers | Loss before → best | Outcome |
|---|---|---|---:|---|---|
| 1 | early December, until Dec 7 | Qwen3-1.7B | not recorded here | not recorded here | 0 of 18; answers in the wrong form |
| 2 | Dec 7 | Qwen3-1.7B and 4B | 51 (+10 held back) | 3.89 → 0.37 and 3.39 → 0.35 | 3 of 18 each; only "rating reasons" passed |
| 3 | Dec 9 | Qwen3-1.7B, distilled from the tuned 4B | 82 (+10) | – | 23 of 39 on a practice test (18 before), still 3 of 18 on the real one |
| 4 | Dec 26 | Qwen3-4B | 416 (+54) | 2.49 → 1.38 | 26 of 260 found, 50 before |
| 5 | Dec 26 | Qwen3-8B | 481 (+58) | 1.67 → 1.05 | 44 of 260 found, 53 before |

**Rounds 1 and 2** taught the form of an answer from a few dozen examples. A mistake was found later: they
learned an answer form that the server does not ask for, so the server would have refused every answer. That is why the
prompts now exist only once, in the server, and training takes them from there.

**Round 3 was distillation:** a larger model (the "teacher") answers new questions, and a smaller one (the
"student") learns both the answers and how sure the teacher was of each word. The teacher answered 34 questions, 31
answers passed the checks. The student came close to its teacher, but the teacher was not good enough
itself. This work is on the branch `ai-tara-data-pipeline-98pct`, only on the owner's machine, with its own walkthrough.

**Rounds 4 and 5** aimed at today's task:

1. The 35B invented 44 products (434 threats and 320 damage scenarios) for three methodologies. None
   resembles a product of the test.
2. Parts of each were hidden, and the 35B answered the server's own questions about them.
3. Only answers survived that passed the server's checks and that the 35B, asked again as a judge, called good with a
   specific reason: 2,182 of 2,933 ideas in round 5.
4. Whole products were held back to see when to stop. The best saved step was used (step 400 both
   times); after it the model only learned the practice answers by heart.

Settings, for repeating it: `mlx_lm` 4-bit LoRA, rank 8, the last 16 layers, learning rate 0.0001,
one example at a time, up to 8,192 tokens, only the answer counts for the error, seed 0. Then merged
with the model, converted for llama.cpp and compressed to `Q4_K_M`. The 8B took about 2.5 hours on an
Apple M2 Max with 32 GB.

## What we learned

- **Tuning taught style, not knowledge.** A few hundred examples can show a small model how a good reason sounds.
  They cannot teach it how a car or a museum gateway is attacked. So it writes
  convincing reasons with invented facts.
- **More invented practice data will probably not fix that.** Better data would be ideas that real analysts
  accepted, edited or rejected in the app, with the customer's consent.
- **Checks helped more than tuning.** The server gives the model the whole analysis, lets it name only
  entries that exist, and drops ideas that repeat something or state a number the project does not have.
- **A high score can mean nothing.** 95% (Gear 1) came from test questions that resembled the training. Always
  hold back whole trees or whole products, and test on work written by people.

## Asking differently instead of training (2026-12-27)

After five rounds of tuning without a usable result we kept the model and changed the question. We compared
nine ways of asking for attack paths on three analyses, and checked the chosen one on all eight.

- **What we saw:** each way found 12 to 20 of 43 hidden paths, but not the same ones. Together they found 30.
  The model knows more than one answer shows.
- **What it forgets when asked once:** the plain tricks. It goes from connection to connection and leaves out
  leaked passwords, a former owner who still has access, a missing check, a deceived operator.
- **What we built:** the app remembers which ideas it has shown. Asked again, the model reads that list and, for
  attack paths, has to look in six areas: communications, hardware, people, physical access, software, supply.
  These are the domains of attack of the public catalog CAPEC. Ideas still waiting for a decision stay, and rejected
  ones do not come back.
- **What did not help:** checklists of all places or all attack patterns, the other attack trees as examples, and
  letting the model think before it answers. Some took more than twice as long.
- **What it costs:** the ideas of the second look are weaker. For attack paths 65% were rated good and 8% wrong,
  against 82% and 4% for the first look.

The full table is in [`RESULTS.md`](../tools/assist-model/RESULTS.md).

**A fault we found on the way:** when a check refuses one text, the gateway asks for that text again. The question
still listed all lines, so now and then the model wrote all of them into the one text it could give, and that was
refused as too long. In a stress test this lost 3 of 128 threat texts. One sentence in the second question
("nothing about the other lines") cured it: 128 of 128.

## Technical work around the model

| Part | What it does | Where |
|---|---|---|
| Questions to the model | One copy of all prompts; a large project is shortened, never the entry asked about | `crates/aegis-server/src/ai_gateway/prompt.rs`, `missed.rs` |
| Answer form | The model can only choose assets and categories that exist (JSON schema) | `ai_gateway/` |
| Checks | Drops repeats, wrong numbers, the wrong language, and changes that do not apply | `ai_gateway/` |
| Approval | A feature works only after this model passed the built-in test of 117 questions with these prompts | `aegis-golden --mode live`, `ai_golden_gate.json` |
| Review in the app | Each idea with its reason; accept is one step that can be undone | `crates/aegis-workbench/src/app/suggestions.rs` |
| Switch | AI is off until an administrator turns it on; without it the buttons are not shown | `docs/deployment.md` |

## Files that were removed, and how to get them back

After this comparison the weaker models were deleted from the owner's machine. They were never in git.

| Removed | How to get it back |
|---|---|
| Qwen3-1.7B, 4B and 8B for training | `mlx-community/Qwen3-{1.7B,4B,8B}-4bit` on Hugging Face; downloaded again by the training script |
| Qwen3-1.7B, 4B and 8B, untuned, for llama.cpp | `Qwen/Qwen3-1.7B-GGUF`, `Qwen/Qwen3-4B-GGUF` and `Qwen/Qwen3-8B-GGUF` on Hugging Face |
| The tuned 4B and 8B as complete models | Merge the kept adapters again: the last steps of `tools/assist-model/missed/train.sh` |

Kept, but not in git: the 35B, the small adapters of rounds 4 and 5, and the practice data
(`tools/assist-model/data/missed`; the 35B needed hours to write it).

To repeat the comparison or test a new model, follow
[`tools/assist-model/missed/README.md`](../tools/assist-model/missed/README.md).
A new model is worth using if it beats 99 of 260 with no more wrong ideas, or comes close on a much
smaller machine.
