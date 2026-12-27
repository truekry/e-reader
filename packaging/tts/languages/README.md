# Stimmen für e-reader installieren

Der Reader funktioniert auch mit diesem leeren Sprachordner. Für das Vorlesen
benötigst du eine CPU mit AVX2 (x86-64-v3), ein Windows-Audiogerät und pro
Sprache etwa 220 MB Speicherplatz zuzüglich der Stimmen.

1. Öffne in **Einstellungen → Vorlesen → ⓘ** die [Sprachübersicht von Kyutai](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages).
   Getestete [Revision 0fc18535ef60b43603130f82832a2b6dbbe6b04b](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/0fc18535ef60b43603130f82832a2b6dbbe6b04b/languages).
   Beachte die [Modellkarte](https://huggingface.co/kyutai/pocket-tts-without-voice-cloning)
   und die dort angegebene [Lizenz CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)
   einschließlich Namensnennung und Kennzeichnung von Änderungen.
2. Wähle `german`, `english`, `french` oder `spanish`. Lade `model.safetensors`, `tokenizer.json`
   und mindestens eine Stimme aus `embeddings` **derselben Sprache** herunter.
   Nutze den Download der Datei; eine gespeicherte HTML-Seite oder ein Git-LFS-Zeiger
   genügt nicht. Weitere Stimmen brauchen nur ihre eigene Datei.
3. Lege neben `e-reader.exe` folgende Ordner und Dateien an:

```text
tts/languages/
  german/
    model.safetensors
    tokenizer.json
    embeddings/juergen.safetensors
  english/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
    embeddings/anna.safetensors
  french/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
  spanish/
    model.safetensors
    tokenizer.json
    embeddings/alba.safetensors
```

4. Wähle **Erneut einlesen** und die gewünschte Stimme. Fehlt eine frühere
   Auswahl, wähle sie nach dem Kopieren erneut. Prüfe bei Ladefehlern die
   Ordnernamen, die Revision und die Größe der Dateien. Stelle bei beschädigter
   Engine oder Konfiguration die Originaldateien aus dem Reader-ZIP wieder her.
   Nutze keine eigenen YAML-Dateien oder ausführbaren Dateien aus Modellordnern.
5. Starte im Buch mit **Strg+R**. Bis zum Stopp bleibt manuelles Scrollen
   und Blättern im Kapitel gesperrt, auch während einer Pause. Bei aktivem
   automatischem Kapitelwechsel liest der Reader im nächsten Kapitel weiter.
   Das Öffnen der Einstellungen beendet die Wiedergabe.

**Pausen:** Unter **Vorlesen** kannst du für Satzende, festen Zeilenumbruch
und Absatzende getrennt 0 bis 5000 ms wählen (Standard 200, 350 und 600 ms).
Automatischer Zeilenumbruch durch die Fensterbreite erzeugt keine Pause.
Trenner wie `***`, `- - -` und `...` zählen als Satzende, auch wenn sie
allein zwischen zwei Absätzen stehen. Die Pausen
ersetzen die feste Stille am Ende des Audiostreams. Je nach Stimme und
Rechenleistung kommen natürliche Sprechpausen und Ladezeiten hinzu.

**Wörterbuch:** Wähle unter **Vorlesen** Englisch und trage beispielsweise `Pegasi` mit der
Sprechweise `pegasee` ein. Teste `Two Pegasi fly. Pegasus stays.` Die Vorschau
zeigt die Ausgabe für alle vier Sprachen auch ohne installierte Stimme.
Im Buch bleibt der Originaltext erhalten. Sichere
`pronunciation.json` zusammen mit den anderen Dateien im Datenordner.
Beim Update die selbst installierten Sprachordner separat übernehmen.

**Datenschutz:** Die lokale Engine stellt während der Sitzung einen
HTTP-Dienst auf `127.0.0.1` bereit. Andere lokale Programme können diesen
Dienst erreichen. Nutze das Vorlesen nur auf einem vertrauenswürdigen Rechner.
