# What the analyst missed: tuning and measuring a local model

The app asks a model for threat scenarios, damage scenarios and ways to attack that an analysis
does not have yet, each with the reason why it belongs there, and for the reasons of entries the
analyst wrote. These scripts tune a small model for
that and measure any model at it. Results: [../RESULTS.md](../RESULTS.md).

**The test: hide and recover.** Parts of a finished analysis are hidden (every second threat, every
second damage scenario, one branch of an attack tree) and the model is asked what is missing. For
reasons only the author's texts are hidden. The
analyses are the six examples of the app and the museum showcase in English and Japanese, all
written by hand. **They are never used for training.** Training uses products a larger open model
invents (`products.json`), none of them close to a product of the test.

The prompts and the answer checks exist once, in the server's gateway
(`crates/aegis-server/src/ai_gateway`). The scripts reach them through `aegis-golden`, so what is
trained and measured is what the app sends.

## Steps

Needs `llama-server` and `llama-quantize` (llama.cpp), `uv`, and Apple Silicon for `train.sh`.
Generated files belong in `../data` and `../adapters`, which git ignores.

```sh
cd tools/assist-model/missed
cargo build -p aegis-server --bin aegis-golden
python3 test_missed.py

# 1. Practice analyses from a larger model behind any OpenAI-compatible server
./teacher.py ../data/missed/practice http://127.0.0.1:18095

# 2. Training rows: hide parts, let the larger model answer the gateway's own request, and keep
#    only the ideas that pass the gateway's checks and that the larger model, asked again as a
#    judge, calls good with a specific reason. Takes hours; a run that stopped goes on
./rows.py ../data/missed/practice ../data/missed/rows http://127.0.0.1:18095

# 3. Tune; stop the larger model first, both do not fit into 32 GB
LLAMA_CPP=<llama.cpp checkout> ./train.sh ../data/missed/rows ../adapters/missed-4b

# 4. The test: all questions about what was missed, asked through the gateway
AEGIS_WIDE_SUITE=/tmp/wide.json cargo test -p aegis-client --test golden_suite
python3 kit.py /tmp/wide.json /tmp/hidden.json
./run.sh ../adapters/missed-4b/model.gguf /tmp/hidden.json /tmp/tuned-4b.json

# 5. What came back, and what the other ideas are worth, judged by the larger model
./judge.py http://127.0.0.1:18095 /tmp/hidden.json /tmp/tuned-4b.json
```

The judge is a model too. Read a sample of its verdicts (`*.judged.json`) before you trust a figure,
and never compare figures that different judges gave.

## Publish an adapter

The product uses the larger model without tuning, so publish an adapter only as a research record.
[model-card.md](model-card.md) says what it can and cannot do; its figures are for the 8B.

```sh
cd tools/assist-model/adapters/missed-8b/adapter
cp ../../../missed/model-card.md README.md
hf auth login                                      # once, with a token that may write
hf upload <account>/<name> . . --private           # makes the repository, private at first
```

Look at the page, then make it public in its settings on Hugging Face. Upload only this folder: two
files and the card. The rows it was trained on stay here.

`example.json` is one practice analysis, for the tests and to show the format.
