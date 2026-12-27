# ADR 0081: The model proposes what was missed, checks keep it in the project, a person decides

- Status: accepted (jobs 248, 249, 260 to 265, 270). The owner saw the figures and asked on 2026-12-26
  to merge this and to remove the weaker models.
- Date: 2026-12-26, decision 10 added 2026-12-27
- Scope: `aegis-server` (`ai_gateway`, `golden*`, `bin/aegis-golden`), `aegis-proto`, `aegis-client` (`suggest.rs`), `aegis-workbench` (`suggestions.rs`), `deploy`, `tools/assist-model/missed`
- Requirements: AI-04, AI-06, AI-07, AI-09, D12
- Changes: ADR 0055, section 3 (the Gear 1 predictor in the app)

## Context

The owner's goal for AI: find the threat scenarios, damage scenarios and attack paths the analyst
did not think of, and say for each why it belongs in the analysis, from a model that runs locally.

The features of wave 1 did not do that. They asked for whole answers from a list of names, the
tuned adapters answered in a shape the gateway refused, and the golden gate existed but the running
server never loaded one.

## Decisions

1. **The model has the ideas.** `ProposeAiMissed` asks for threat scenarios, damage scenarios or
   further ways through one attack tree. The model reads the whole analysis: product, scope,
   components, interfaces, data flows, assets, assumptions and what is there already. Each idea
   comes with its reason, and the app shows the reason next to it ("Why it belongs here").
   For threats and damage scenarios the analyst wrote, the same call proposes the reason: first for
   those with the shortest texts. It is added below the analyst's words, in the description of a
   threat or the rationale of a damage scenario, and refused if those words changed meanwhile.
2. **Checks keep an idea inside the project.** An answer can only name assets, damage scenarios and
   places the project has, and a category that breaks a property its asset must keep (JSON schema at
   the provider, checked again by the server). An idea that repeats the analysis, states a number the
   project does not have, is in the wrong language or does not apply cleanly is dropped.
3. **A person decides.** Ideas are suggestions apart from the project. The buttons are there only
   when an administrator has switched the AI features on (`GetServerInfo`). Accept applies one as a normal
   change marked as made by AI; the decision goes into the AI audit log.
4. **The model does not rate.** On 74 impact ratings of the examples' authors the best local model
   matched 18, and 25 with the scale explained. A proposed damage scenario arrives unrated, a proposed
   attack step too.
5. **Around existing facts the model only words them.** Open threats by the methodology, rating
   reasons, the summary and translation keep facts from the engine; the text is checked against them.
6. **Default model by measurement: Qwen4-35B-A3B, untuned, on the customer's hardware.** The test
   hides parts of eight hand-written analyses and asks for them; `tools/assist-model/RESULTS.md` has
   the figures. Qwen3-4B and Qwen3-8B, tuned on 416 and 481 practice answers, found fewer hidden
   entries than without tuning and wrote more wrong ideas, so no adapter of our own is served.
   Why each model was not chosen, and what was tuned: `docs/ai-model-history.md`.
7. **One source of prompts, one gate.** `ai_gateway/prompt.rs` and `missed.rs` are the only copy of
   the prompts; training and evaluation take them from `aegis-golden --mode prompts`.
   `aegis-golden --mode live` measures through the same gateway and writes `ai_golden_gate.json`.
   Without an entry for this feature, prompt version, provider and model the server refuses the
   feature, and audits the refusal.
8. **No model file in the app.** The Gear 1 predictor is gone from `suggest.rs`: no installer ever
   carried its file, and on 192 steps of trees it had not seen, its three best guesses held the right
   step 33 times. Without a model on the server an attack tree still gets unrated steps from the
   built-in table.
9. **One call limit** in `aegis-proto`: 5 minutes for calls that wait for a language model, 30
   seconds for all others, for server and client.

10. **A second look asks differently** (2026-12-27). `ProposeAiMissedRequest.seen` carries the titles of the
   ideas the session has shown. They are refused if they come back, and for attack paths the answer has
   one place for each of CAPEC's six domains of attack instead of one list. The app keeps the titles while
   the project is open, and keeps ideas that wait for a decision when new ones arrive. Measured: 126 of
   260 hidden entries after two looks, 99 after one; `RESULTS.md` has the ways of asking that did not
   help. The titles come from the client, so they allow no number and cannot leave the data block.

## What the gate does not say

For the ideas it counts how many hidden threats came back by asset and category, how many hidden
damage scenarios by asset, and whether almost every question about a tree brought a usable path. It
does not say whether an idea is good or its reason convinces. `RESULTS.md` reports that separately,
from a judge model and from a blind reading.

## Alternatives

- **Only the engine finds open threats, the model words them.** Reliable, and still there as its own
  feature, but it can only name what the methodology already lists. It was tried as the whole answer
  and rejected by the owner.
- **Trust the prompt instead of checking the answer:** the 4B model stated counts of its own in all 48
  count checks of the first run.
- **Allow cleartext HTTP to a model on another host:** refused. `deploy/compose.assist.yaml` forwards
  from the server's loopback address instead.

## Consequences

- An edited prompt, another model or another suite version has no approval until measured again.
- The recommended model needs a machine with 32 GB of memory or a graphics card with 24 GB.
- The caller names the project's classification; the server does not know it. The app always sends
  `restricted`. Until projects carry a classification, a rule that lets public projects use a cloud
  model can be bypassed by a changed client.
