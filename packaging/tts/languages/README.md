# Install voices for e-reader

Reading works with this folder empty. To listen, you need an x86-64-v3 CPU
with AVX2, a Windows audio device and about 220 MB of storage per language
plus the voices you choose.

## Download a language

1. Open **Settings → Read aloud → ⓘ** or visit
   [Kyutai's language catalog](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages).
   The reader was tested with [revision 0fc18535ef60b43603130f82832a2b6dbbe6b04b](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/0fc18535ef60b43603130f82832a2b6dbbe6b04b/languages).
   See the [model card](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning)
   and [CC BY 4.0 license](https://creativecommons.org/licenses/by/4.0/) for
   attribution and requirements when making changes.
2. Choose `english`, `german`, `french` or `spanish`. Download `model.safetensors`,
   `tokenizer.json` and at least one file from the **same language's**
   `embeddings` folder. Use the file download button. Saved HTML pages and
   Git LFS pointers won't work. Each extra voice needs just its own embedding.
3. Start with one language. Keep the folder names exactly as shown, relative
   to `e-reader.exe`:

```text
tts/languages/
  english/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
    embeddings/anna.safetensors
  german/
    model.safetensors
    tokenizer.json
    embeddings/juergen.safetensors
  french/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
  spanish/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
```

## Choose and test a voice

Under **Settings → Read aloud**, choose **Rescan** and select a voice. Select
a previously missing voice again after copying its files. If loading fails,
check folder names, revision and file sizes. Restore a damaged engine or
configuration from the original reader ZIP. Avoid custom YAML files and
executables from model folders.

Open a book and press `Ctrl+R` to listen. Press `Ctrl+P` to pause or resume,
or `Ctrl+S` to stop. Manual scrolling and page turns stay locked until you stop,
including during pauses. With automatic chapter changes enabled, playback
continues into the next readable chapter. Opening Settings stops playback.

### Pauses

Set separate delays of 0–5,000 ms for sentences, explicit line breaks and
paragraphs. Defaults are 200, 350 and 600 ms respectively. Visual line wrapping
adds no pause. Separators such as `***`, `- - -` and `...` count as sentence
endings even between paragraphs. These settings replace the fixed silence at
the end of the audio stream. Natural pauses and loading time vary by voice
and CPU.

### Pronunciation dictionary

In **Read aloud**, add an English rule for `Pegasi` with the pronunciation
`pegasee`. Try `Two Pegasi fly. Pegasus stays.` The preview shows the text
for all four languages even without installed voices. The book keeps its
original spelling. Back up `pronunciation.json` with the other profile files
and copy your installed language folders separately when updating.

**Privacy:** The local engine runs an HTTP service on `127.0.0.1` during the
session. Other programs on your PC can reach it. Use read-aloud on a trusted
computer.
