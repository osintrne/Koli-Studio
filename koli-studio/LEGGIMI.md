# koli studio

Un posto solo per Claude Code, Codex e Antigravity. Lavorano davvero sui file della cartella che scegli: sono i programmi veri, con il tuo account, non una chat che li imita.

L'interfaccia è tutta in koli, circa 14.500 righe. Ciò che koli non ha (la finestra, i pixel, le lettere, la shell, il browser, il mouse) lo fa una libreria Rust, `desktop`, chiamata con `extern`.

## Aprirla

- **Windows**: estrai tutto e fai doppio clic su `koli-studio.exe`, con `desktop.dll` accanto. Non è firmata, quindi Windows può chiedere conferma.
- **Linux x64** (Ubuntu 22.04, Debian 12 o più recenti): `./koli-studio`, con `libdesktop.so` accanto.

Al primo avvio chiede in quale cartella si lavora e resta lì. Una cartella si apre anche trascinandola sulla finestra o come argomento: `koli-studio C:\progetti\sito`.

## Cosa serve

- Almeno uno tra Claude Code (`claude`), Codex (`codex`) e Antigravity CLI (`agy`). Se manca o è vecchio, l'app mostra il comando che ci pensa; se non hai fatto l'accesso, il pulsante con la chiave.
- Google Chrome, Edge, Brave o Chromium per il browser interno.
- `koli` nel `PATH`, o accanto all'app, solo per i progetti koli (`/check`, `/start`, `/build`, `F5`).

## Come si usa

- **Chi risponde**: tocca uno dei tre loghi. Con `Ctrl` e un clic ne accendi un secondo, di un altro servizio: il primo lavora, il secondo controlla e corregge, e si parlano da soli.
- **Modello e impegno**: a destra nella casella. **Permessi**: l'icona a sinistra, o `Maiusc Tab`. **Strumenti**: chiave e cacciavite, uno per uno.
- **Il codice** compare a destra mentre lo scrivono. Quando nasce un progetto arriva la sfera.
- **I pensieri** scorrono sotto «Thinking»; finito, toccando «Done in» si rileggono insieme ai passi. Accanto a una pagina appena fatta, il globo la apre nel browser interno.
- **Il logo in alto a destra** apre il programma vero in un terminale, sulla stessa conversazione. La freccia accanto fa scegliere la cartella.

Nella casella: `/` per i comandi (ci sono tutti quelli di Claude Code: quelli che hanno bisogno della sua schermata si aprono nel terminale), `@` per un file, `!` per un comando nel terminale, `Ctrl V` per un'immagine.

| Tasti | |
|---|---|
| `Ctrl N` `Ctrl O` | conversazione nuova, un'altra cartella |
| `Ctrl K` | cerca file, conversazioni e comandi |
| `Ctrl J` `Ctrl G` `Ctrl ⇧ O` | terminale, modifiche, browser |
| `Ctrl B` `Ctrl ⇧ B` `Ctrl ⇧ M` | barra laterale, pannello, pannello a tutta finestra |
| `Ctrl L` | torna alla casella |
| `Ctrl S` `Ctrl F` `F5` | nell'editor: salva, cerca, esegue il programma koli |
| `Ctrl +` `Ctrl -` `Ctrl 0` | grandezza |
| `Esc` | ferma chi lavora, e si riprende lo schermo |

## Cosa possono fare gli agenti

Oltre ai loro strumenti, ricevono quelli dello studio:

- creare sessioni, scriverci, aspettare e leggere le risposte, anche di un altro servizio, e affidare compiti a sub-agent;
- aprire una pagina nel browser interno, guardarla, premere, scrivere, leggere la console;
- guardare lo schermo e usare mouse e tastiera nelle altre app;
- aprire file, pannelli, terminale e tema dello studio, e farti una domanda.

Prima di farlo **chiedono**: per lo schermo, per un sito nuovo, per una pagina fatta da un file fuori dal progetto, per un comando nel terminale dello studio. Con «Accesso completo» non chiedono più, e questa scelta non si conserva tra un avvio e l'altro. Una sessione creata da un agente non ha mai più permessi di chi l'ha creata e lavora solo nelle cartelle che hai aperto tu.

Mentre un agente usa lo schermo lo studio diventa una striscia in alto, sempre in vista: `Esc` o il pulsante e il mouse torna tuo.

## Cambiarla

Modifica i file `.koli`, chiudi l'app e avvia `compila.bat`; su Linux `koli build main.koli -o koli-studio`. Rust non serve: la libreria è già compilata.

Per cambiare la libreria: `cargo build --release` dentro `ponte`, poi copia qui `desktop.dll` (o `libdesktop.so`) da `ponte/target/release`.

| File | Cosa fa |
|---|---|
| `main.koli` | il ciclo, la disposizione, le scorciatoie, gli ordini |
| `ui.koli` | colori, animazioni, pulsanti, menu, il caricatore |
| `box.koli` `commands.koli` `tools.koli` | la casella, i comandi `/`, gli strumenti |
| `chat.koli` `view.koli` `mark.koli` | conversazioni, come si vedono, il Markdown |
| `engine.koli` `agent.koli` | ciò che è uguale per tutti gli agenti |
| `claude.koli` `codex.koli` `agy.koli` | come si parla con ognuno |
| `studio.koli` | gli strumenti che lo studio dà agli agenti |
| `live.koli` | il codice mentre nasce, e la sfera |
| `browser.koli` `term.koli` | il browser e il terminale |
| `panel.koli` `editor.koli` `field.koli` `syntax.koli` | le schede a destra, l'editor, i campi, i colori |
| `diff.koli` `review.koli` `project.koli` | cosa è cambiato, accettarlo o annullarlo |
| `files.koli` `side.koli` `palette.koli` `find.koli` | albero dei file, barra laterale, ricerca |
| `store.koli` | ciò che si ricorda tra un avvio e l'altro |
| `guide.koli` `vesti.koli` | l'aiuto, icona e nome dell'`.exe` |

Conversazioni e impostazioni stanno in `%APPDATA%\koli-studio`, su Linux in `~/.local/share/koli-studio`.

## Di chi sono i pezzi

Le licenze sono in `licenze`: caratteri Google Sans e Google Sans Code (OFL), icone Material Symbols (Apache 2.0) e Material Icon Theme (MIT), loghi degli agenti da LobeHub Icons (MIT), la sfera Generating Orb di Space UI (MIT), il caricatore LatticeLoader di React Bits (MIT con Commons Clause: va bene dentro un'app, anche a pagamento, ma non si può rivendere da solo), i crate Rust.

Claude è un marchio di Anthropic, Codex di OpenAI, Antigravity di Google: questa app non è loro.
