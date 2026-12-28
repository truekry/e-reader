# Pocket TTS in e-reader

The original review of Pocket TTS v4.0.1 covered e-reader 0.5. The inventory
below also includes the two configurations added in 1.0.0.

[Install voices](../packaging/tts/languages/README.md) ·
[English and German model tests](VOICE-TESTS.md) · [1.0.0 tests](TEST-REPORT-1.0.0.md)

## Distributed files

Packaging copies these files from `packaging/tts/` to `tts/` beside `e-reader.exe`.

| File | Bytes | SHA-256 |
|---|---:|---|
| `pocket-tts.exe` | 22,080,000 | `813cabfc2f8fc7a4e5310deda6025426b3164610dd9f3c3098a6078e5cc1895a` |
| `LICENSE-pocket-tts.txt` | 1,046 | `36516aefdc84c5d5a1e7485425913a22dbda69eb1930c5e84d6ae4972b5194b9` |
| `config/english.yaml` | 1,638 | `17eaeb84f08d653cc9c8027da24155ad098542a0045fd84cd98c4b6dac6a0459` |
| `config/german.yaml` | 1,563 | `60026fdb6ebe1ced7046aae6ada41cec6f2aa0dd7f2a2a97f714e6947a9f106e` |
| `config/french.yaml` | 1,318 | `2f6b20f484c77dcb277cdd68025ec53666cf48741fa673e90c4570768f5deb1a` |
| `config/spanish.yaml` | 1,308 | `8d5ee835405f0c33f3b459a61070a221ec3f884dcc6b2caf42266d92d4238852` |

Models, tokenizers, embeddings and reference audio are excluded. The renamed
license is the original MIT text. Neither the archive nor the upstream tag
includes a copyright line in `LICENSE`. The unsigned EXE has blank `FileVersion`
and `ProductVersion` resources. Release v4.0.1 ships CLI version 3.3.0.

## Provenance and verification

| Item | Value |
| --- | --- |
| [Upstream release](https://github.com/kyutai-labs/pocket-tts/releases/tag/v4.0.1) | Published 2026-10-21T13:14:05Z |
| Tag and commit | `v4.0.1` → `a922b912dfa366975294afb568d815b305acde5d` |
| [Windows archive](https://github.com/kyutai-labs/pocket-tts/releases/download/v4.0.1/pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip) | `pocket-tts-3.3.0-x86_64-pc-windows-msvc.zip`, 7,914,990 bytes |
| Expected and measured SHA-256 | `98753041f2e65744b989776f87bccb93f1f574a08afe1890c5427ec94cd6309c`, matching the GitHub digest and [SHA256SUMS](https://github.com/kyutai-labs/pocket-tts/releases/download/v4.0.1/SHA256SUMS) |
| Contents | `LICENSE` and `pocket-tts.exe` under `pocket-tts-3.3.0-x86_64-pc-windows-msvc/`. PE machine `0x8664` (x86-64). |
| [Source archive](https://codeload.github.com/kyutai-labs/pocket-tts/zip/refs/tags/v4.0.1) | 986,416 bytes, SHA-256 `1fe8b71cf0c21ddeb0573249bb77a65aff79ebcd406369fd05edc2fadfff2f1a` |

The archive digest was verified before extraction and before each launch.
The source archive was inspected in a temporary directory. No source files
were copied into the project.

In `packaging/tts`, `pocket-tts.exe --help`, `--version`, `serve --help`,
`generate --help` and `export-voice --help` all exited with code 0 without
models. The version was `pocket-tts 3.3.0`. These checks established startup
on an Intel Core i7-8700K (6 cores, 12 threads, `IsProcessorFeaturePresent(40)`
returned true). They did not exercise inference or a CPU lacking AVX2.

## Local configuration

The YAML files derive from Kyutai's v4.0.1 configurations for
[English](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/english.yaml),
[German](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/german.yaml),
[French](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/french.yaml) and
[Spanish](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/pocket_tts/config/spanish.yaml).
PyYAML comparison confirmed exactly three changes:

- Set `weights_path` to `languages/<language>/model.safetensors`.
- Remove `weights_path_without_voice_cloning` to eliminate the remote fallback.
- Set `flow_lm.lookup_table.tokenizer_path` to `languages/<language>/tokenizer.json`.

No active line contains `hf://`, `http://` or `https://`. The
[reader](../src/tts/server.rs) sets the process working directory to `tts/`,
where the engine resolves model and tokenizer paths. It passes absolute local
paths for `--config` and `--default-voice`.

```text
tts/
  pocket-tts.exe
  LICENSE-pocket-tts.txt
  config/
    english.yaml
    german.yaml
    french.yaml
    spanish.yaml
  languages/
    README.md                    # only file shipped in this folder
    <language>/
      model.safetensors
      tokenizer.json
      embeddings/<voice>.safetensors
```

## Behavior inferred from the upstream Rust source

References below point to [v4.0.1](https://github.com/kyutai-labs/pocket-tts/tree/v4.0.1/rust/src).
These are source observations unless a measurement is identified. External
crates, particularly `xn-ptts` and `xn`, were outside the source archive and
were not reviewed separately.

### Startup

- [`main.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/main.rs)
  lines 58–82: `serve` accepts `--host` (default `localhost`), `--port`
  (8000), `--config`, `--default-voice`, `--language`, `--quantize` and
  `--reload` (ignored). [`Config::load`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/config.rs)
  lines 248–251 rejects combining `--config` and `--language`.
- `main.rs` lines 153–163 and 217–227: the CPU build uses up to four tensor
  threads by default. `RAYON_NUM_THREADS` overrides this. `generate` rejects
  devices other than `cpu` and does not support `--checkpoint`.
- `main.rs` lines 289–308 and [`server.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/server.rs)
  lines 68–77: the server loads the model and resolves the default voice before
  binding the port. Health checks and port conflicts therefore occur after loading.
- **Always supply a local `.safetensors` file via `--default-voice`.** Without
  it, `serve --config` selects the Alba reference audio URL for custom weights
  (`main.rs` lines 299–304 and [`defaults.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/defaults.rs)
  lines 173–187).

### File resolution and offline use

- [`download.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/download.rs)
  lines 9–19 and 36–77: `download_if_necessary` returns local paths unchanged.
  `hf://` uses `hf_hub::HFClientSync` and the Hugging Face cache. Upstream
  comments mention `HF_TOKEN`, `HF_ENDPOINT`, `HF_HOME` and saved login state.
  HTTP(S) uses `reqwest` and `~/.cache/pocket_tts` in the user's profile.
- `config.rs` lines 264–288 accepts `.yaml` and `.yml`, resolves the path and
  reads it locally. `--language` selects bundled upstream YAMLs containing
  `hf://` references (`build.rs` lines 29–42). The reader uses local `--config`.
- [`model.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/model.rs)
  lines 136–171 and [`weights.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/weights.rs)
  lines 186–247 resolve `weights_path`, `mimi.weights_path` and `flow_lm.weights_path`
  through the same function. A missing local file raises a load error.
- [`tokenizer.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/tokenizer.rs)
  lines 13–40 uses `tokenizers::Tokenizer::from_file` for JSON and SentencePiece
  otherwise. Relative paths resolve against the working directory.
- `model.rs` lines 238–241, 306–365 and 565–578 import prepared voice state
  only from `.safetensors` and check `transformer.layers.<i>.self_attn/cache`
  tensors and shapes against the model. Shape mismatches should fail loading;
  that failure was not tested directly.
- `server.rs` lines 189–205: `voice_url` accepts HTTP(S), `hf://` or built-in
  names and rejects local paths with HTTP 400. The reader omits this field,
  uses the process default voice and sets `HF_HUB_OFFLINE=1`. The inspected
  local configuration, model, tokenizer and voice paths trigger no downloads.
  See the [empty-cache checks and network sampling limits](VOICE-TESTS.md).

### HTTP and streaming WAV

`server.rs` lines 61–66 and 116–299 describe these routes:

| Request | Behavior |
| --- | --- |
| `GET /health` | HTTP 200 and `{"status":"healthy"}` once the model and default voice are loaded. |
| `POST /tts` | Required `text`, optional `voice_url` or multipart `voice_wav`. Empty text returns 400, missing text 422 and both voice fields together 400. |
| `GET /` | Embedded HTML for manual testing. The reader does not use it. |

The server accepts URL-encoded fields (`axum::Form<Vec<(String, String)>>`)
and multipart data. The reader sends UTF-8 URL-encoded `text`. Responses use
`Content-Type: audio/wav` and `Content-Disposition: attachment; filename=generated_speech.wav`
without `Content-Length`. The Windows probe confirmed chunked transfer.

[`audio.rs`](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/src/audio.rs)
lines 120–126, 159–251 and 314–326:

- A 44-byte header precedes decoded mono 16-bit PCM chunks. The model sets
  the sample rate (24 kHz for English and German). Leave
  `FIRST_CHUNK_LENGTH_SECONDS` at 0.0 for immediate first-chunk delivery.
- **Read to the end of the HTTP stream.** The non-seekable output leaves
  placeholder sizes in the header: `data` = 2,000,000,000 bytes (one billion
  frames) and `RIFF` = 2,000,000,036. Count the actual PCM bytes received.
- `finalize()` appends 200 ms of silence per response (4,800 frames or
  9,600 bytes at 24 kHz), including every separate sentence request.

After headers are sent, generation failures are logged and interrupt the
body without changing HTTP status. Clients must detect truncated transfers.
Disconnecting sets `stop` and ends generation. A mutex serializes `/tts`
requests within each process (`server.rs` lines 27–28 and 235–299).

### CPU requirements and integrity

The [target flags](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/rust/.cargo/config.toml)
specify `-C target-cpu=x86-64-v3` with AVX2 and FMA (Intel Haswell/AMD Zen or
newer). The [Windows release workflow](https://github.com/kyutai-labs/pocket-tts/blob/v4.0.1/.github/workflows/rust-release.yml)
adds `-C target-feature=+crt-static` for `x86_64-pc-windows-msvc`. The upstream
Rust README, lines 14–15, confirms the baseline. There is no runtime fallback.
The [voice scanner](../src/tts/voices.rs) disables speech when AVX2 is missing.

The reader checks the engine's SHA-256 and compares all four YAML files with
embedded copies byte for byte. It cannot certify the origin or revision of
user-installed models, tokenizers and voices. Use matching files from the
[tested revision](../packaging/tts/languages/README.md). Local programs can
reach the speech service on `127.0.0.1` during playback.
