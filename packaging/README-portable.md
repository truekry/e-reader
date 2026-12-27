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
  Buch. Strg+G oder ein Rechtsklick auf den Lesefortschritt öffnet „Gehe zu“
  für Kapitelnummer und Prozentposition. Zurück und Vorwärts
  (Alt+Umschalt+Links/Rechts) folgen Sprüngen über Suche, Inhalt, Lesezeichen,
  Links, Fußnoten und Fortschritt; Alt+Links/Rechts wechselt weiterhin das
  Kapitel. „Zur letzten Lesestelle“ kehrt zur regulären Lesestelle zurück.
  Der klickbare Fortschrittsstreifen am unteren Rand der Fenster-Titelleiste
  zeigt Kapitel, Prozent und geschätzte Restzeit zum Lesen und Hören; ein Klick
  springt dorthin. Tooltip und Dialog „Gehe zu“ zeigen die vollständigen
  Angaben zu Kapitel und Buch samt Restzeiten auch bei schmalem Fenster.
  F11 schaltet Vollbild um, Esc schließt zuerst Dialoge, hebt sonst die
  Textauswahl auf und verlässt danach das Vollbild.
- **Lesen:** Unter **Einstellungen → Typografie** wählst du den Lesemodus:
  Scrollen (Standard), Einzelne Seite oder Doppelseite. In der Scrollansicht
  scrollen die Pfeiltasten hoch/runter weich und zeilenweise, Bild
  hoch/runter seitenweise; automatisches Scrollen ist dort mit 10–300 px/s
  einstellbar. In den Seitenmodi blätterst du mit Mausrad, Pfeiltasten, Bild
  hoch/runter oder Klick auf den linken/rechten Seitenrand; über
  Kapitelgrenzen wird das nächste bzw. vorherige Kapitel geladen. Text wählst
  du per Ziehen mit der Maus, auch über Absätze hinweg; Doppelklick wählt ein
  Wort, Dreifachklick einen Absatz. Rechtsklick in die Auswahl → „Kopieren“
  oder Strg+C kopiert den Klartext; Absatzumbrüche bleiben erhalten, reine
  Bildschirmumbrüche nicht. Rechtsklick in den Buchtext bietet außerdem „Ab
  hier vorlesen“ ab der angeklickten Stelle an; mit Auswahl erscheint
  zusätzlich „Auswahl vorlesen“, das nur die Auswahl wiedergibt und an deren
  Ende stoppt. Die Leseeinstellungen öffnest du über das
  Zahnradsymbol, das die früheren Aa-Schaltflächen ersetzt. Dort kannst du
  Tastenkürzel, Schrift, Schriftgröße, Zeilenabstand, Textbreite, Ränder, Blocksatz,
  Silbentrennung, Absatz- und Zeichenabstand, Buchfarben sowie Sepia als Theme
  ändern. Eine installierte Leseschrift wählst du im Dropdown unter
  **Typografie**. Fehlt sie, nutzt der Reader eingebettete TTF-/OTF-Schriften
  des Buchs, sonst Serif. Eigene Text- und Hintergrundfarben gelten nur für
  die Lesefläche; der Kontrast wird nötig angepasst. Bilder vergrößerst du per
  Klick; die Vergrößerung schließt per Klick auf die Lesefläche oder Esc, ohne
  Klicks an darunterliegende Links, Seitenwechsel oder Bedienelemente
  durchzureichen. Fußnotenlinks öffnen ein Popup mit dem verlinkten Absatz oder
  einem eigenen Hinweis, wenn die Fußnote fehlt; „Gehe zu“ springt dorthin.
  Schrift, Layout, Lesemodus und Buchfarben werden pro Buch
  gespeichert; globale Einstellungen wie Theme, Covergröße, Vorlesen,
  Auto-Scroll und Tastenkürzel bleiben im Regal.
- **Vorlesen:** [Stimmen manuell installieren](tts/languages/README.md).
  Sprachmodelle und Stimmen sind nicht im ZIP enthalten und werden separat
  unter `tts\languages` installiert.
  Im Buch startet Strg+R das Vorlesen. Strg+P pausiert oder setzt fort,
  Strg+S stoppt. Unter **Einstellungen → Tastenkürzel** kannst du alle
  drei ändern. Mit Strg+Pfeil hoch/runter änderst du die Lautstärke in
  5-%-Schritten, ebenfalls frei belegbar. Im Kapitel-Editor speichert
  Strg+S weiterhin den Text.
  Am Kapitelende liest der Reader automatisch im nächsten Kapitel weiter, am
  Buchende stoppt er; ein manueller Kapitelwechsel beendet die Wiedergabe. Die
  Pfeilknöpfe in der Kopfzeile springen zum vorherigen oder nächsten Satz, auch
  pausiert. Bei ausreichender Breite stehen Stopp, Pause/Fortsetzen und
  Einschlaftimer mit Beschriftung in der Kopfzeile, bei schmalem Fenster als
  Symbole mit Tooltip. Der Einschlaftimer bietet 5, 10, 15, 30 oder 60 Minuten,
  zeigt die Restzeit und lässt sich im selben Menü abbrechen; nach Ablauf
  pausiert das Vorlesen und wird mit „Fortsetzen“ weitergeführt.
  Das Sprechtempo stellst du unter **Einstellungen → Vorlesen** von 0,5× bis
  2,0× in 0,05-Schritten ein; die Tonhöhe bleibt möglichst unverändert, je nach
  Stimme können Artefakte auftreten. Die Buchstimme wird pro Buch gespeichert
  und ist von der globalen Stimmwahl getrennt; öffnest du ein Buch ohne
  gespeicherte Stimme, wird eine passende installierte Stimme für die
  Buchsprache nur vorgeschlagen und vorausgewählt (Deutsch oder Englisch), nicht
  automatisch als Buchstimme gespeichert. Der zuletzt gehörte Satz wird pro Buch
  gespeichert; manuelles Scrollen oder ein Sprung im Kapitel hat Vorrang für die
  Leseposition, die Hörposition läuft weiter und beim Stoppen springt die
  Leseposition nicht zum gehörten Satz zurück. Nach einem Neustart setzt das
  Vorlesen dort fort, wenn die Leseposition im selben Kapitel noch auf denselben
  Satz zeigt.
  Öffne **Einstellungen → Vorlesen**. Das eingekreiste i zeigt die Installation.
  Daneben kannst du eigenen Text eingeben und mit der gewählten Stimme
  abspielen. Der Testsatz ist auf 120 Zeichen begrenzt, auch beim Einfügen;
  Umlaute zählen als ein Zeichen. Die Vorschau verwendet auch noch
  ungespeicherte Wörterbuchregeln.
  Die Lautstärke stellst du in der Stimmen-Box oder unten rechts im Kapitel ein.
  Die Textvorschau und das Wörterbuch funktionieren auch ohne Stimmen.
- **Umziehen:** Schließe das Programm, dann kopiere den ganzen Ordner. In
  `data\library.sqlite3` stecken die Bücher, in `data\state.json` die Einstellungen
  und Lesepositionen sowie Lesezeichen, Stimme pro Buch, Hörpositionen und
  Leseprofile (Schrift, Layout, Lesemodus, Buchfarben). Die Ausspracheregeln
  liegen separat in `data\pronunciation.json`. Eigene Sprachmodelle und Stimmen
  unter `tts\languages` sind nicht im ZIP enthalten und werden separat
  übernommen. Für ein Update kopiere `data` in den neuen Programmordner.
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

Right-click the book text → Read aloud from here starts at the clicked passage;
with a selection the menu also offers Read aloud selection, which reads only
the selection and stops at its end. At the end of a chapter read-aloud
continues in the next chapter automatically and stops at the end of the book; a
manual chapter change ends playback. The header arrow buttons step to the
previous or next sentence, also while paused. On wide windows Stop,
Pause/Resume and Sleep timer appear with labels, on narrow windows as icons
with tooltips. The sleep timer offers 5, 10, 15, 30 or 60 minutes, shows the
remaining time and can be cancelled in the same menu; when it ends, playback is
paused and can be resumed. Set Speech rate under Settings → Read aloud from
0.5× to 2.0× in 0.05 steps; the pitch stays as unchanged as possible, and
artifacts can occur depending on the voice. The book voice is stored per book
and kept separate from the global voice choice; when a book has no stored
voice, an installed voice matching the book language is only suggested and
preselected (German or English), not automatically saved as the book voice.
The last heard sentence is stored per book; manual scrolling or a jump within
the chapter takes precedence for the reading position, the hearing position
keeps advancing, and stop does not jump the reading position back to the heard
sentence. After a restart read-aloud resumes there when the reading position
still points to the same sentence in the same chapter.

Under Settings → Typography choose the reading mode (Scroll, Single page, Two
pages), justification, hyphenation, paragraph spacing and letter spacing. In
Scroll mode auto-scroll advances at 10–300 px/s and continues into the next
chapter. Appearance offers Sepia and custom book text and background colours
for the reading area only, with automatic contrast correction. Font, layout,
reading mode and book colours are saved per book; global settings such as
theme, cover size, read-aloud, auto-scroll and shortcuts remain global. In the
paged modes turn pages with the mouse wheel, arrow keys, Page Up/Down or a
click near the left or right edge, including across chapter boundaries. Click
an image to enlarge it; click the reading area or press Esc to close it,
without the closing click passing through to links, page turns or controls
underneath. Footnote links open a popup with the linked paragraph, or its own
notice if the footnote is missing, and a Go to action. Ctrl+G or
right-clicking the progress bar opens Go to for chapter number and
percentage; Back and Forward (Alt+Shift+Left/Right) follow jumps while
Alt+Left/Right still changes chapters, and Return to reading position goes
back to the regular place. The clickable progress strip at the bottom of the
window title bar shows chapter, percentage and estimated remaining reading
time (220 words/min) and listening time (150 words/min × speech rate); its
tooltip and Go to show the full chapter and book details also on narrow
windows. New shortcuts can be changed under Settings →
Keyboard shortcuts. Speech models and voices are not included in the ZIP;
`pronunciation.json` stays separate in `data`.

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

Un clic droit dans le texte du livre → « Lire à voix haute à partir d'ici »
commence au passage cliqué ; avec une sélection, le menu propose aussi « Lire
la sélection à voix haute », qui ne lit que la sélection et s’arrête à sa fin.
En fin de chapitre, la lecture à voix haute continue automatiquement dans le
chapitre suivant et s’arrête à la fin du livre ; un changement de chapitre
manuel arrête la lecture. Les boutons fléchés de l’en-tête passent à la phrase
précédente ou suivante, même en pause. Sur une fenêtre large, Arrêter,
Pause/Reprendre et Minuterie de sommeil apparaissent avec leur libellé, sur une
fenêtre étroite sous forme d’icônes avec info-bulle. La minuterie de sommeil
propose 5, 10, 15, 30 ou 60 minutes, affiche le temps restant et s’annule dans
le même menu ; à son terme, la lecture se met en pause et peut être reprise. Le
Débit de parole se règle sous Réglages → Lecture à voix haute de 0,5× à 2,0×
par pas de 0,05 ; la hauteur du son reste aussi inchangée que possible, des
artefacts pouvant apparaître selon la voix. La voix du livre est enregistrée
par livre et séparée du choix global ; si un livre n’a pas de voix
enregistrée, une voix installée correspondant à la langue du livre est
seulement proposée et présélectionnée (allemand ou anglais), sans être
enregistrée automatiquement comme voix du livre. La dernière phrase entendue
est enregistrée par livre ; un défilement manuel ou un saut dans le chapitre
est prioritaire pour la position de lecture, la position d’écoute continue
d’avancer et l’arrêt ne ramène pas la position de lecture à la phrase
entendue. Après un redémarrage, la lecture à voix haute reprend là si la
position de lecture pointe encore vers la même phrase du même chapitre.

Sous Réglages → Typographie, choisissez le mode de lecture (Défilement, Page
unique, Deux pages), la justification, la césure, l’espacement des paragraphes
et des lettres. En mode Défilement, le défilement automatique avance à
10–300 px/s et passe au chapitre suivant. Apparence propose Sépia et des
couleurs de texte et de fond personnalisées pour la seule zone de lecture,
avec correction automatique du contraste. Police, mise en page, mode de
lecture et couleurs du livre sont enregistrés par livre ; les réglages
globaux (thème, taille de couverture, lecture à voix haute, défilement
automatique, raccourcis) restent globaux. En mode pages, tournez avec la
molette, les flèches, les touches Page précédente/Page suivante ou un clic
près du bord gauche ou droit, y compris entre chapitres. Cliquez sur une image
pour l’agrandir ; un clic sur la zone de lecture ou Échap la ferme, sans
transmettre le clic aux liens, au changement de page ni aux commandes situés
dessous. Les liens de note ouvrent une fenêtre avec le paragraphe lié ou un
message propre si la note est introuvable, et l’action Aller à. Ctrl+G ou un
clic droit sur la bande de progression en bas de la barre de titre de la
fenêtre ouvre Aller à pour le numéro de chapitre et le pourcentage ; Retour et
Avancer (Alt+Maj+Gauche/Droite) suivent les sauts, Alt+Gauche/Droite change
toujours de chapitre, et Reprendre la lecture revient au point habituel. La
bande de progression cliquable, en bas de la barre de titre de la fenêtre,
affiche le chapitre, le pourcentage et les durées restantes estimées : lecture
(220 mots/min) et écoute (150 mots/min × vitesse de parole) ; son info-bulle et
Aller à affichent les détails complets du chapitre et du livre, même sur une
fenêtre étroite. Les nouveaux raccourcis se modifient sous Réglages → Raccourcis
clavier. Les modèles vocaux et les voix ne sont pas inclus dans le ZIP ;
`pronunciation.json` reste séparé dans `data`.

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

El clic derecho en el texto del libro → «Leer en voz alta desde aquí» empieza
en el pasaje pulsado; con una selección, el menú ofrece además «Leer selección
en voz alta», que lee solo la selección y se detiene al final de esta. Al
final de un capítulo, la lectura en voz alta continúa automáticamente en el
capítulo siguiente y se detiene al final del libro; un cambio de capítulo
manual detiene la reproducción. Los botones de flecha de la cabecera avanzan a
la frase anterior o siguiente, también en pausa. En ventanas anchas, Detener,
Pausar/Reanudar y Temporizador de sueño aparecen con etiqueta; en ventanas
estrechas, como iconos con información sobre herramientas. El temporizador de
sueño ofrece 5, 10, 15, 30 o 60 minutos, muestra el tiempo restante y se puede
cancelar en el mismo menú; al terminar, la reproducción se pausa y se puede
reanudar. La Velocidad de lectura se ajusta en Ajustes → Leer en voz alta de
0,5× a 2,0× en pasos de 0,05; el tono se mantiene lo más intacto posible y
pueden aparecer artefactos según la voz. La voz del libro se guarda por libro y
separada de la elección global; si un libro no tiene voz guardada, una voz
instalada adecuada para el idioma del libro solo se propone y preselecciona
(alemán o inglés), sin guardarse automáticamente como voz del libro. La última
frase escuchada se guarda por libro; el desplazamiento manual o un salto dentro
del capítulo tiene prioridad para la posición de lectura, la posición de
escucha sigue avanzando y al detener no se vuelve a la frase escuchada. Tras
reiniciar, la lectura en voz alta continúa ahí si la posición de lectura sigue
apuntando a la misma frase del mismo capítulo.

En Ajustes → Tipografía eliges el modo de lectura (Desplazamiento, Página
única, Dos páginas), la justificación, la división de palabras, el espaciado
de párrafos y el espaciado entre letras. En el modo Desplazamiento, el
desplazamiento automático avanza a 10–300 px/s y continúa en el capítulo
siguiente. Apariencia ofrece Sepia y colores personalizados de texto y fondo
solo para el área de lectura, con corrección automática del contraste. La
fuente, el diseño, el modo de lectura y los colores del libro se guardan por
libro; los ajustes globales (tema, tamaño de portada, lectura en voz alta,
desplazamiento automático, atajos) siguen siendo globales. En los modos de
página, pasa páginas con la rueda, las flechas, las teclas de página anterior
y siguiente o un clic cerca del borde izquierdo o derecho, también entre
capítulos. Haz clic en una imagen para ampliarla; un clic en la zona de lectura
o Esc la cierra, sin pasar el clic a los enlaces, al cambio de página ni a los
controles inferiores. Los enlaces de nota abren una ventana con el párrafo
enlazado o un aviso propio si falta la nota, y la acción Ir a. Ctrl+G o el clic
derecho en la franja de progreso en el borde inferior de la barra de título de
la ventana abre Ir a para el número de capítulo y el porcentaje; Atrás y
Adelante (Alt+Mayús+Izquierda/Derecha) siguen los saltos,
Alt+Izquierda/Derecha cambia de capítulo como antes, y Volver al punto de
lectura regresa al punto habitual. La franja de progreso clicable, en el borde
inferior de la barra de título de la ventana, muestra el capítulo, el
porcentaje y los tiempos restantes estimados: lectura (220 palabras/min) y
escucha (150 palabras/min × velocidad de lectura); su información sobre
herramientas y el diálogo Ir a muestran los datos completos de capítulo y
libro también en ventanas estrechas. Los nuevos atajos se cambian en Ajustes →
Atajos de teclado. Los modelos de voz y las voces no se incluyen en el ZIP;
`pronunciation.json` sigue aparte en `data`.

**Backup / Sauvegarde / Copia de seguridad:** Close the app / Fermez
l’application / Cierra la aplicación → copy / copiez / copia `data\`
(`library.sqlite3`, `state.json` with reading profiles, `pronunciation.json`).
Keep / Gardez / Conserva `portable.flag`. Speech models and voices under
`tts\languages` are not in the ZIP.

Windows 10/11 x64 · OpenGL · Offline · `LICENSES.md` · `docs\`
