---
license: apache-2.0
base_model: mlx-community/Qwen3-8B-4bit
base_model_relation: adapter
library_name: mlx
pipeline_tag: text-generation
language:
  - en
  - ja
tags:
  - lora
  - threat-modeling
  - tara
  - cybersecurity
---

# TARA missed-items adapter for Qwen3-8B (research record)

A LoRA adapter that asks one question of a finished threat analysis (TARA): what
is missing, and why does it belong there? It proposes threat scenarios, damage
scenarios and attack paths, each with a reason.

**Do not use it in a product.** On our own test it found fewer hidden entries than
the model it was tuned from and stated more wrong facts. AegisTARA does not use it;
it uses a larger model without tuning. We publish it so that others can see what
this kind of tuning did and did not do.

## Results

Parts of eight analyses written by hand were hidden, 260 entries in all, and the model
was asked what is missing. A larger language model judged the answers. It is the
model in the last row, so that row may be flattering. No security analyst has rated them yet.

| Model | Hidden entries found | Ideas judged good | Ideas judged wrong |
|---|---|---|---|
| Qwen3-8B, not tuned | 53 of 260 (20%) | 42% | 7% |
| **this adapter** | 44 of 260 (17%) | 49% | 19% |
| Qwen4-35B-A3B, not tuned (what AegisTARA uses) | 99 of 260 (38%) | 84% | 2% |

## Training

481 practice answers about invented products, written by a larger open model and
kept only when they passed automatic checks. No customer data and none of the test
analyses. LoRA rank 8, scale 20, last 16 layers, learning rate 1e-4, batch size 1,
best checkpoint at step 400 of 600, seed 0, Apple MLX.

## Use

Needs a Mac with Apple Silicon.

```sh
hf download <account>/<name> --local-dir adapter
uvx --from mlx-lm mlx_lm.generate --model mlx-community/Qwen3-8B-4bit \
  --adapter-path adapter --max-tokens 800 --prompt "..."
```

It was trained on the exact prompts of the AegisTARA server. Other prompts give
weaker answers. A person has to check every idea; the model must not rate risks.

## More

Every model we tried, the settings and the reasons:
[docs/ai-model-history.md](https://github.com/eNipu/AegisTARA/blob/master/docs/ai-model-history.md).
Scripts: [tools/assist-model/missed](https://github.com/eNipu/AegisTARA/tree/master/tools/assist-model/missed).
