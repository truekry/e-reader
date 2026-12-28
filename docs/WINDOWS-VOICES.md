# Windows system voices: evaluation for 0.8.0

The reader uses Pocket TTS exclusively. This evaluation led to no changes to
the engine or dependencies.

## Local inventory

On December 26, 2026 the registry check collected key and language identifiers
only. It collected no personal data or voice names.

| Source | Tokens | de-DE | en-US |
|---|---:|---:|---:|
| SAPI 5 Desktop (`HKLM\SOFTWARE\Microsoft\Speech\Voices\Tokens`) | 3 | 1 | 2 |
| 32-bit view (`WOW6432Node\...\Speech\Voices\Tokens`) | 3 | 1 | 2 |
| OneCore (`HKLM\SOFTWARE\Microsoft\Speech_OneCore\Voices\Tokens`) | 6 | 3 | 3 |

The 32-bit view duplicates the desktop tokens. Availability varies by machine.
No integration or listening tests took place.

## Engineering considerations (unverified)

- SAPI 5 and OneCore use locally installed voices. Cloud voices were outside
  the inventory. No Windows voices ship with the reader.
- Desktop voices use COM (`SpVoice`/SAPI 5). OneCore availability depends on
  Windows. The enabled `windows-sys` features lack COM and Speech support.
  Integration would require additional features or COM bindings and tests.
- SAPI `Rate` ranges from −10 to 10. Mapping it to `speech_rate` (0.5×–2.0×
  in 0.05 steps) would be approximate, with no pitch guarantee.
- Direct output to the default device bypasses the Pocket TTS pipeline.
  Sentence and word events vary by voice. Highlighting, selection playback
  and listening positions would require timing estimates or event handling.
  SAPI supports cancellation. Latency and event frequency were not measured.
- Pronunciation, sound and voice availability depend on the installation.

Any future fallback would need separate tests for missing voices, rate and
timing. That decision remains open.
