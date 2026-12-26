# e-reader · Windows x64

## Deutsch

Entpacke das ZIP in einen beschreibbaren Ordner und starte `e-reader.exe`.
Ziehe ein oder mehrere Bücher ins Regal oder nutze den Import. Unterstützt
werden EPUB, PDF mit Text, DOCX, ODT, TXT, Markdown und HTML. Der Reader
legt eine eigene Kopie an. Öffnest du eine Datei über die Kommandozeile,
wird sie ebenfalls importiert und direkt angezeigt.

- **Regal:** Ein Klick auf das Cover öffnet das Buch an der letzten Lesestelle.
  Ein Rechtsklick zeigt Details, Bearbeiten, Export und Löschen. Die Covergröße
  änderst du unter **Einstellungen → Typografie**.
- **Fenster:** Ziehe die Titelleiste zum Verschieben, doppelklicke zum
  Maximieren oder Wiederherstellen. Mit Esc verlässt du die Einstellungen.
- **Bearbeitung:** Im Regal änderst du Titel, Autor und Beschreibung. Im
  Buch öffnest du den Kapiteleditor über Rechtsklick → „Kapitel bearbeiten“;
  die Änderung betrifft nur den Buchtext. Speichern (Strg+S) führt zurück zur
  Lesestelle. Esc bricht ab und fragt bei Änderungen nach. Eine Leerzeile
  trennt Absätze. Überschriften, Fett-, Kursiv- und sonstige Auszeichnungen
  bleiben in bestehenden Absätzen möglichst erhalten; neu eingefügte Absätze
  sind schlichter Klartext. Die Originaldatei bleibt erhalten. Exportiere das
  Original oder die aktuelle Lesefassung als EPUB. Beim Löschen entfallen
  beide Kopien im Regal.
- **Navigation:** Strg+F sucht, F3 und Umschalt+F3 wechseln den Treffer.
  Strg+B setzt ein Lesezeichen. Unter Inhalt → Lesezeichen öffnet ein
  Doppelklick die Stelle; das gilt weiterhin unabhängig von der Auswahl im
  Buch. F11 schaltet Vollbild um, Esc schließt zuerst Dialoge, hebt sonst die
  Textauswahl auf und verlässt danach das Vollbild.
- **Lesen:** Die Pfeiltasten hoch/runter scrollen weich und zeilenweise,
  Bild hoch/runter seitenweise. Alt+Links/Rechts wechselt das Kapitel. Text
  wählst du per Ziehen mit der Maus, auch über Absätze hinweg; Doppelklick
  wählt ein Wort, Dreifachklick einen Absatz. Rechtsklick in die Auswahl →
  „Kopieren“ oder Strg+C kopiert den Klartext; Absatzumbrüche bleiben erhalten, reine
  Bildschirmumbrüche nicht. Die Leseeinstellungen öffnest du über das
  Zahnradsymbol, das die früheren Aa-Schaltflächen ersetzt. Dort kannst du
  Tasten, Schrift, Zeilenabstand, Textbreite, Ränder und Farben ändern.
  Wähle eine installierte Leseschrift im Dropdown unter **Typografie**. Falls
  sie fehlt, verwendet der Reader Serif.
- **Vorlesen:** [Stimmen manuell installieren](tts/languages/README.md).
  Im Buch startet Strg+R das Vorlesen. Strg+P pausiert oder setzt fort,
  Strg+S stoppt. Unter **Einstellungen → Tastenkürzel** kannst du alle
  drei ändern. Mit Strg+Pfeil hoch/runter änderst du die Lautstärke in
  5-%-Schritten, ebenfalls frei belegbar. Im Kapitel-Editor speichert
  Strg+S weiterhin den Text.
  Öffne **Einstellungen → Vorlesen**. Das eingekreiste i zeigt die Installation.
  Daneben kannst du eigenen Text eingeben und mit der gewählten Stimme
  abspielen. Der Testsatz ist auf 120 Zeichen begrenzt, auch beim Einfügen;
  Umlaute zählen als ein Zeichen. Die Vorschau verwendet auch noch
  ungespeicherte Wörterbuchregeln.
  Die Lautstärke stellst du in der Stimmen-Box oder unten rechts im Kapitel ein.
  Die Textvorschau und das Wörterbuch funktionieren auch ohne Stimmen.
- **Umziehen:** Schließe das Programm, dann kopiere den ganzen Ordner. In
  `data\library.sqlite3` stecken die Bücher, in `data\state.json` die Einstellungen
  und Lesepositionen. Für ein Update kopiere `data` in den neuen Programmordner.
  Behalte `portable.flag` neben der EXE. Ohne diese Datei wird `%APPDATA%\e-reader`
  verwendet. Sichere den Ordner regelmäßig; die Daten liegen unverschlüsselt vor.

## English

Ctrl+F searches, F3 and Shift+F3 move between matches. Ctrl+B adds a
bookmark. Double-click a bookmark in the sidebar to jump to it; this still
works regardless of text selection in the book. F11 toggles full screen.
Esc closes dialogs first, otherwise clears the text selection, and then
leaves full screen.

Extract the ZIP to a writable folder and run `e-reader.exe`. Import or drop
books onto the shelf. EPUB, text PDFs, DOCX, ODT, TXT, Markdown and HTML are
supported. Click a cover to read, right-click for book actions. Adjust cover
size in Settings → Typography. Esc leaves settings. Use the book actions
to edit metadata, export the original or current EPUB, or delete both stored
copies. In the book, open the chapter editor via right-click → Edit chapter;
the change affects only the book text. Ctrl+S saves and resumes reading.
Arrow keys scroll smoothly. Esc cancels and asks if there are changes. A blank
line separates paragraphs.
Existing headings and inline formatting are kept where possible; new
paragraphs are plain text. The original file is preserved.

Select text by dragging the mouse, across paragraphs too; double-click selects
a word, triple-click a paragraph. Right-click the selection → Copy or press
Ctrl+C to copy plain text; paragraph breaks are kept, visual line wraps are not. The
gear icon replaces the previous Aa buttons and opens the reading settings,
where you can change reading layout, OLED mode and keyboard bindings. For
local speech, install a model, tokenizer and voice manually under
`tts/languages` using the link in Settings. Requires AVX2. In a book, Ctrl+R
starts reading aloud, Ctrl+P pauses or resumes, and Ctrl+S stops it. All three
can be changed under Settings → Keyboard shortcuts. Adjust the read-aloud
volume in the voice box or near the bottom-right corner of the chapter.
Ctrl+Up and Ctrl+Down change it in 5% steps and can be rebound under Settings
→ Keyboard shortcuts. The preview test sentence is limited to 120 characters,
including pasted text; umlauts count as one character.

## Français

Ctrl+F lance la recherche, F3 et Maj+F3 parcourent les résultats. Ctrl+B
ajoute un signet. Double-cliquez sur un signet du panneau latéral pour le
rejoindre ; cela vaut toujours, indépendamment de la sélection dans le livre.
F11 active ou quitte le plein écran. Échap ferme d’abord les boîtes de dialogue,
sinon efface la sélection du texte, puis quitte le plein écran.

Décompressez le ZIP dans un dossier accessible en écriture et lancez
`e-reader.exe`. Importez ou déposez les livres dans la bibliothèque (EPUB,
PDF texte, DOCX, ODT, TXT, Markdown, HTML). Cliquez pour lire, faites un clic
droit pour les actions. Réglez la taille des couvertures dans les réglages
de typographie. Échap ferme les réglages. Modifiez les métadonnées dans la
bibliothèque. En lecture, ouvrez l’éditeur de chapitre par clic droit →
« Modifier le chapitre » ; la modification ne porte que sur le texte du livre.
Ctrl+S enregistre et reprend la lecture. Échap annule et demande en cas de
modification. Une ligne vide sépare les paragraphes. Les titres et la mise
en forme existants sont conservés autant que possible ; les nouveaux
paragraphes sont en texte brut. La suppression retire les deux copies de la
bibliothèque.

Pour sélectionner du texte, faites glisser la souris, y compris sur plusieurs
paragraphes ; le double-clic sélectionne un mot, le triple-clic un paragraphe.
Un clic droit dans la sélection → « Copier » ou Ctrl+C copie le texte brut ; les sauts de
paragraphe sont conservés, pas les retours à la ligne visuels. L’icône
d’engrenage remplace les anciens boutons Aa et ouvre les réglages de lecture.
Les réglages incluent la mise en page, le mode OLED et les raccourcis.
Pour la lecture à voix haute, installez manuellement un modèle, son tokenizer et
une voix sous `tts/languages` via le lien des réglages. AVX2 requis.
Dans un livre, Ctrl+R démarre la lecture à voix haute, Ctrl+P met en pause
ou reprend, et Ctrl+S l’arrête. Ces raccourcis se modifient dans les réglages.
Le volume se règle dans l’encadré de la voix ou en bas à droite du chapitre.
Ctrl+Haut et Ctrl+Bas le modifient par pas de 5 %, avec des raccourcis
modifiables dans les réglages. La phrase de test de l’aperçu est limitée à
120 caractères, y compris lors du collage ; les lettres accentuées comptent
comme un seul caractère.

## Español

Ctrl+F abre la búsqueda, F3 y Mayús+F3 recorren los resultados. Ctrl+B añade
un marcador. Haz doble clic en un marcador del panel lateral para ir a él;
esto sigue funcionando independientemente de la selección de texto en el
libro. F11 alterna la pantalla completa. Esc cierra primero los cuadros de
diálogo, si no borra la selección de texto y después sale de la pantalla
completa.

Extrae el ZIP en una carpeta con permiso de escritura y ejecuta `e-reader.exe`.
Importa o arrastra libros a la biblioteca (EPUB, PDF con texto, DOCX, ODT,
TXT, Markdown, HTML). Haz clic para leer o clic derecho para ver las acciones.
Ajusta las portadas en Ajustes → Tipografía. Esc cierra los ajustes.
Puedes editar metadatos en la biblioteca. Al leer, abre el editor de capítulos
con clic derecho → «Editar capítulo»; el cambio solo afecta al texto del libro.
Ctrl+S guarda y vuelve a la lectura. Esc cancela y pregunta si hay cambios.
Una línea vacía separa párrafos. Los títulos y formatos existentes se
conservan siempre que sea posible; los párrafos nuevos son texto sin formato.
Puedes exportar el original o el EPUB actual y eliminar las dos copias de la
biblioteca.

Para seleccionar texto, arrastra el ratón, también entre párrafos; el doble
clic selecciona una palabra y el triple clic un párrafo. El clic derecho dentro
de la selección → «Copiar» o Ctrl+C copia el texto sin formato; se conservan los saltos
de párrafo, no los saltos de línea visuales. El icono de engranaje sustituye a
los antiguos botones Aa y abre los ajustes de lectura, donde puedes cambiar
la presentación, el modo OLED y las teclas. En un libro, Ctrl+R inicia la
lectura en voz alta, Ctrl+P pausa o reanuda y Ctrl+S la detiene. Puedes cambiar
estos atajos en Ajustes → Atajos de teclado. Ajusta el volumen en el cuadro de
voz o en la esquina inferior derecha del capítulo. Ctrl+Arriba y Ctrl+Abajo lo
cambian en pasos del 5 %; los atajos se pueden cambiar en Ajustes.
Para la lectura en voz alta, instala manualmente un modelo, su tokenizador y
una voz en `tts/languages` desde el enlace de los ajustes. Requiere AVX2.
La frase de prueba de la vista previa está limitada a 120 caracteres, también
al pegar; las letras con tilde o diéresis cuentan como un carácter.

**Backup / Sauvegarde / Copia de seguridad:** Close the app / Fermez
l’application / Cierra la aplicación → copy / copiez / copia `data\`
(`library.sqlite3` + `state.json`). Keep / Gardez / Conserva `portable.flag`.

Windows 10/11 x64 · OpenGL · Offline · `LICENSES.md` · `docs\`
