# AutoEQ · Projecto-mixer

AutoEQ è un equalizzatore a 10 bande scritto in Rust. Su Windows riconosce il brano in riproduzione su Spotify Desktop attraverso i controlli multimediali di sistema (GSMTC) e applica la curva tramite WASAPI e il DSP interno. Per riconoscere il brano non servono credenziali API di Spotify.

**AutoEQ può funzionare offline.** Quando il [catalogo locale](#catalogo-musicale-offline) è disponibile, l’agente lo consulta prima della cache e dei servizi online. **Track EQ** calcola la curva del brano combinando generi, caratteristiche musicali e indicazioni sulla versione. Se mancano dati utili, **Live EQ** può analizzare l’audio della sorgente selezionata.

[Primo avvio](#primo-avvio-su-windows) · [Regolazione dei guadagni](#regolare-track-eq) · [Catalogo offline](#catalogo-musicale-offline) · [Risoluzione dei problemi](#risoluzione-dei-problemi) · [Sviluppo](#sviluppo-e-verifiche)

> **Ambito dell’effetto audio**
>
> AutoEQ elabora il mix di una seconda uscita Windows e lo riproduce sul dispositivo predefinito. Occorrono due uscite distinte. I flussi protetti o esclusivi possono essere esclusi dalla cattura.

## Primo avvio su Windows

**Con l’eseguibile già compilato**, apri `winbuild\AutoEQ.exe`. Il catalogo offline si trova in `winbuild\data\catalog.sqlite` ed è gestito con Git LFS. Se dopo il clone il file è di pochi byte, installa Git LFS ed esegui `git lfs pull` dalla radice del progetto. Per trasferire l’app su un altro PC, copia l’eseguibile, la sottocartella `data`, `LEGGIMI.txt` e `LICENZE.txt`.

**Partendo dai sorgenti**, installa [Rust stabile](https://rustup.rs/) con supporto all’edizione 2024 e gli strumenti di compilazione C++ di Visual Studio per il target MSVC. Dopo un clone Git, segui [Ricostruire il catalogo](#ricostruire-il-catalogo) per ottenere i dati offline. Avvia l’app dalla radice del repository con `cargo run --locked -p autoeq`.

### Collegare Spotify e verificare il catalogo

1. Imposta le cuffie come uscita predefinita. In **Impostazioni → Sistema → Audio → Mixer volume** assegna Spotify a una seconda uscita, per esempio un monitor HDMI. Per evitare il doppio ascolto, silenzia fisicamente gli altoparlanti del monitor lasciando attivo il volume Windows.
2. In **Audio Devices** premi **Use as source** sulla seconda uscita. Ripeti la selezione a ogni avvio e inizia a volume basso.
3. Apri **Settings → Metadata agent**. Se l’agente è fermo, premi **Start**. Attiva **Check the offline catalog first**. Per lavorare solo in locale lascia disattivati **MusicBrainz** e **Last.fm**.
4. Riproduci un brano su Spotify Desktop. In **Dashboard** verifica il titolo, la modalità **Auto** e lo stato **EQ ON**. In **Settings → Metadata agent** cerca la fonte `Zenodo` per confermare che il catalogo ha riconosciuto il brano.

In **Dashboard** e **Equalizer**, **WASAPI · Live (Pre-EQ)** mostra lo spettro a 24 bande, il livello RMS e il picco della sorgente prima dei filtri. Funziona anche in **Manual** e **Bypass**. Se vedi **DEMO MODE**, disattiva **Settings → Demo Spectrum Mode** per visualizzare il segnale reale.

Per confrontare il risultato con il suono originale usa **Bypass**. **Audio Devices → Restore Neutral EQ** azzera la correzione. Per tornare alla riproduzione diretta, premi **Stop routing** e ripristina l’uscita di Spotify nel mixer Windows.

## Avvio con npm

Con Node.js, npm e gli strumenti di compilazione Rust installati, chiudi eventuali istanze di AutoEQ anche dalla barra delle applicazioni. Dalla radice del progetto scegli una modalità.

- `npm run dev` e `npm start` avviano la modalità normale. Su Windows segui la procedura sopra per applicare le curve con WASAPI.
- `npm run simulate` avvia AutoEQ con brani e audio simulati (`--simulate`). Il suono del sistema rimane invariato.

La prima compilazione può richiedere alcuni minuti. Non serve `npm install`.

Per eseguire i test di tutto il workspace Rust usa `npm test`.

## Dal cambio di brano alla curva

Il diagramma mostra il percorso delle informazioni in modalità automatica. Il segnale audio resta sul dispositivo. L’agente lavora sui metadati.

```mermaid
flowchart TD
    A["Spotify Desktop o lettore simulato"] --> B["Titolo, artista e album"]
    B --> C["Regole locali e preferenze salvate"]
    B -.-> D["Agente in background"]
    D -->|Prima scelta| N[("Catalogo Zenodo locale")]
    N -->|Risultato utile| G{"Come scegliere la curva?"}
    N -->|Assente, disattivato o senza corrispondenza utile| E[("Cache SQLite")]
    E -->|Dati validi| G
    E -->|Se necessario e abilitato| F["MusicBrainz e Last.fm in ordine configurabile"]
    F -->|Generi e tag| G
    C --> G
    G -->|Preferenza applicabile| H["Curva salvata"]
    G -->|Track EQ attivo| I["Calcolo dei 10 guadagni"]
    G -->|Track EQ disattivato| J["Selezione del preset"]
    I -->|Senza descrittori validi, con audio disponibile| P["Live EQ"]
    P --> K
    H --> K["Intensità e compensazione del preamplificatore"]
    I --> K
    J --> K
    K --> L["DSP interno e WASAPI su Windows"]
    K --> M["Uscita simulata su Linux e Docker"]
```

AutoEQ applica subito le regole locali. Se arrivano nuovi metadati, può aggiornare la curva al successivo controllo del lettore, normalmente entro un secondo dalla disponibilità del risultato. Al cambio di brano annulla la ricerca precedente e scarta le risposte obsolete.

## Regolare Track EQ

Apri **Settings → Track EQ**. Le modifiche vengono salvate e applicate al brano corrente al successivo aggiornamento del lettore. **Current track** mostra la curva e i descrittori utilizzati. **Reset Track EQ** ripristina i valori iniziali.

| Controllo nella GUI | Valore iniziale | Effetto |
| --- | ---: | --- |
| Generate a curve from metadata | Attivo | Disattivalo per tornare alla selezione tra i preset |
| Genre and subgenre | 1,00 | Peso relativo del genere e del sottogenere |
| Tags and secondary genres | 0,75 | Peso dei tag e dei generi secondari |
| Version | 1,00 | Peso di indicazioni come `(Live)`, `[Acoustic]` o `- Remix` |
| Bass, Warmth, Presence, Air | 1,00 ciascuno | Moltiplicatori per bassi, calore, presenza e brillantezza |
| Minimum confidence | 0,45 | Esclude le informazioni con affidabilità inferiore alla soglia |
| Reduce changes for less certain matches | Attivo | Attenua il contributo delle informazioni meno affidabili |
| Maximum boost or cut | ±3 dB | Regolabile da 0 a 12 dB per banda in Track EQ e Live EQ, prima dell’intensità globale |
| Intensity, nella barra inferiore | 80% | Scala l’intera curva |

### Come superare i 2 dB

Live EQ ora usa lo stesso limite di Track EQ. Per consentire correzioni fino a **±6 dB**, imposta **Maximum boost or cut** a **6,0 dB**. Il valore stabilisce il massimo consentito per banda. La correzione calcolata può essere inferiore. Con **Intensity** all’80%, una banda calcolata a +6 dB viene applicata a +4,8 dB.

Le bande dei preset e le regolazioni manuali supportano già l’intervallo **da −12 a +12 dB**. Il limite di Track EQ si applica alle curve generate. La compensazione del preamplificatore e la protezione dal clipping restano disponibili.

Per confrontare una registrazione in studio con una versione dal vivo, lascia invariati i pesi di genere e tag. Porta **Version** a zero per escludere l’indicazione `(Live)`, poi ripristinalo a 1,00 e confronta le curve. Se le alte sono troppo presenti, riduci **Air**.

### Come vengono calcolati i guadagni

Il motore considera una sola volta ogni descrittore riconosciuto. Combina i contributi su quattro regioni sovrapposte, centrate a 63 Hz, 315 Hz, 2,4 kHz e 11 kHz. Calcola poi il guadagno alle dieci frequenze dell’equalizzatore, da 31 Hz a 16 kHz. La compensazione automatica del preamplificatore stima il margine necessario per ridurre il rischio di clipping.

La confidenza indica quanto il motore considera affidabile la fonte. Track EQ usa anche i generi disponibili nella sessione multimediale Windows. Se mancano descrittori validi, in Dashboard premi **Enable Auto Track EQ** e scegli la sorgente in **Audio Devices**. Live EQ misura 12 finestre audio prima dei filtri, esclude il silenzio e rispetta il limite impostato in **Maximum boost or cut**. Analizza tutto il mix della sorgente, senza assegnare un genere al brano. La curva resta stabile fino al cambio di brano o alla disponibilità di metadati validi.

### Modalità e preferenze

- **Auto** e **Personal** condividono il calcolo Track EQ. Le associazioni riconosciute per brano, album o artista mantengono la curva salvata. Personal non apprende ancora automaticamente dai ritocchi.
- **Manual** permette di regolare direttamente le bande e il preamplificatore. **Bypass** esclude la correzione.
- **Adaptive** aggiunge alla curva del brano piccole variazioni continue basate sul segnale reale prima dei filtri. Le associazioni salvate per brano, album o artista hanno la precedenza.
- **Presets** contiene [38 profili integrati](assets/presets/). Con una curva generata attiva, **Export Track EQ** la salva in TOML o JSON. Per richiamare una curva su un brano specifico usa **Save Preset / Override → Save & Bind Override** e scegli l’ambito del brano.

### Usare Adaptive

Seleziona la sorgente in **Audio Devices**, avvia un brano e scegli **Adaptive** nella barra inferiore con **EQ ON**. In Dashboard e Equalizer la curva verde mostra il risultato e quella grigia tratteggiata la base. I quattro valori mostrano la correzione di maggiore ampiezza in ogni regione, prima dell’intensità globale.

Il motore analizza quattro finestre al secondo del mix della sorgente WASAPI. Dopo circa tre secondi di segnale utile confronta gli ultimi due secondi con una media di riferimento che cresce fino a venti secondi. Attenua le variazioni persistenti e rilascia la correzione durante il silenzio. Senza audio reale rimane la curva base. Le barre Demo non pilotano mai il motore.

In **Settings → Adaptive EQ** puoi regolare la correzione indipendentemente da Track EQ e Live EQ.

| Controllo | Valore iniziale | Effetto |
|---|---:|---|
| Maximum Adaptive Correction | ±4 dB | Limite della variazione per banda da 0 a ±12 dB, a passi di 0,1 dB |
| Adaptive Strength | 60% | Intensità della sola correzione dinamica |
| Response Speed | Balanced | Velocità di attacco e rilascio, con opzioni Slow e Fast |
| Bass, Warmth, Presence, Air | 100% | Sensibilità per regione. A zero la regione conserva i guadagni di base |
| Show Base Curve | Attivo | Sovrappone la base al grafico della curva applicata |

Il limite è un massimo, non un guadagno fisso. Se la base è a +9 dB e Adaptive richiede altri +5 dB, la banda si ferma a +12 dB. Con **Intensity** all’80% il guadagno diventa +9,6 dB, poi si applicano le impostazioni del preamplificatore. **Reset Adaptive EQ** ripristina i valori della tabella.

## Catalogo musicale offline

Con il catalogo v1 installato, **Settings → Metadata agent** mostra `Offline catalog - 763128 indexed tracks`. Il conteggio indica le righe caricate. La fonte visualizzata per il brano corrente indica se l’agente ha effettivamente usato il catalogo. Quando trova un risultato utile, evita le richieste online per quel brano.

Il catalogo deriva da [Almost a million Spotify tracks, Oleg Fostenko, 2024, v1](https://doi.org/10.5281/zenodo.11453410), pubblicato su Zenodo con licenza [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). La conversione seleziona e normalizza i campi del CSV. Track EQ genera la curva al momento dell’ascolto con le impostazioni correnti. Combina i generi con indicazioni ricavate da acusticità, parlato, energia e ballabilità. I guadagni sono stime di ascolto. Il dataset non contiene curve EQ misurate.

### Copertura e affidabilità

Il CSV v1 contiene **899.702 righe** e occupa circa **931 MB**. Dopo aver escluso le righe con dati insufficienti per la ricerca, l’importatore indicizza **763.128 righe** in un database SQLite di circa **150 MB**. Più edizioni possono riferirsi allo stesso brano. Alcune righe non contengono descrittori utilizzabili dall’equalizzatore.

| Fonte mostrata dall’agente | Righe indicizzate | Confidenza assegnata |
| --- | ---: | --- |
| `Zenodo (artist + title)` | 99.939 | 0,95 con album corrispondente, altrimenti 0,85 |
| `Zenodo (estimated artist)` | 369.059 | 0,72 |
| `Zenodo (album + title)` | 294.130 | 0,58 |

Il motore mantiene le indicazioni di versione nel titolo e preferisce lo stesso album. Se conosce entrambe le durate, scarta differenze superiori a tre secondi. Per le edizioni a pari priorità dello stesso artista, accetta solo descrittori concordanti.

Quando manca l’artista, l’importatore lo stima se almeno due titoli distinti riportano lo stesso artista e gli stessi valori di follower (almeno 10.000), popolarità e generi, senza crediti discordanti. Se manca anche questa stima, il motore richiede una corrispondenza univoca per titolo e album. Quando titolo e album coincidono, serve anche la durata.

I punteggi sono indicativi e le stime possono sbagliare. Per accettare dal catalogo solo brani con artista esplicito, imposta **Minimum confidence** a **0,80**. La soglia vale anche per le altre fonti di Track EQ.

### Dove mettere il database

Il CSV e il database sono esclusi da Git. A ogni avvio AutoEQ cerca il primo catalogo leggibile nel seguente ordine.

1. `data/catalog.sqlite` nella cartella dell’eseguibile. Se sposti AutoEQ, copia anche la sottocartella `data` con il database.
2. `data/catalog.sqlite` nella radice del progetto per gli eseguibili in `target/debug`, `target/release` o `target/standalone`.
3. `catalog.sqlite` nella cartella dati dell’utente, accanto a `autoeq.db`.

L’app apre il catalogo in sola lettura. Il file `data/tracks.csv` serve solo per la ricostruzione.

### Ricostruire il catalogo

Chiudi AutoEQ anche dall’area di notifica. Apri PowerShell nella radice del progetto. Se manca il CSV, scaricalo da Zenodo.

```powershell
New-Item -ItemType Directory -Force data
curl.exe --fail --location --output data/tracks.csv "https://zenodo.org/records/11453410/files/tracks.csv?download=1"
if ($LASTEXITCODE -ne 0) { throw "Download del catalogo non riuscito" }
```

Verifica il file, genera il database e prova il riconoscimento su tre brani. L’importatore controlla l’integrità del nuovo database prima di sostituire quello esistente.

```powershell
if ((Get-FileHash data/tracks.csv -Algorithm MD5).Hash -ne "C32DFFB8F9A62FEC8C5892B464D7EA42") { throw "CSV incompleto o diverso da Zenodo v1" }
cargo run --locked --release -p autoeq-database --example import_catalog
if ($LASTEXITCODE -ne 0) { throw "Importazione del catalogo non riuscita" }
cargo test --locked -p autoeq --bin autoeq zenodo_catalog -- --ignored --nocapture
```

Con il CSV v1, l’importatore stampa `Verified 763128 tracks`. Il test verifica la generazione offline delle curve per *Blinding Lights*, *Master of Puppets* e *Friday I’m In Love – Recorded at Spotify Studios NYC*.

### Risoluzione dei problemi

| Messaggio o sintomo | Cosa verificare |
| --- | --- |
| `Offline catalog not found` | Controlla [dove mettere il database](#dove-mettere-il-database) e riavvia l’app. Il solo CSV non basta. |
| `Offline catalog unavailable` | Verifica che il file SQLite sia leggibile. Se il problema persiste, [ricostruisci il catalogo](#ricostruire-il-catalogo). |
| `Stopped` | Premi **Start** in **Settings → Metadata agent** e verifica che la ricerca nel catalogo sia attiva. |
| `Running - no matching tags` | Verifica titolo, artista, album e soglia di confidenza. Puoi usare Live EQ o salvare una curva personale per il brano. |
| La curva cambia ma il suono resta uguale | Controlla **EQ ON**, escludi **Bypass** e verifica che Spotify usi la stessa uscita scelta come sorgente in **Audio Devices**. |
| `WASAPI in attesa di audio` | Avvia la riproduzione. Nel mixer volume di Windows controlla che Spotify invii l’audio alla seconda uscita e che il volume sia attivo. |

## Agente, cache e privacy

In **Settings → Metadata agent** puoi controllare la raccolta separatamente dal calcolo della curva.

- La raccolta locale è attiva per impostazione predefinita. Per i brani senza corrispondenza utile nel catalogo, SQLite conserva artista, titolo e album nella chiave della cache e, quando disponibili, generi, tag, fonte e confidenza. L’agente salta pubblicità, podcast e brani privi di titolo o artista.
- **Start** avvia la raccolta anche sul brano corrente. **Stop** annulla la ricerca e conserva la cache. La scelta resta valida al riavvio.
- **MusicBrainz** e **Last.fm** sono disattivati inizialmente. Se li abiliti, ricevono artista e titolo. MusicBrainz riceve anche l’album, se disponibile. Per Last.fm inserisci la chiave API e premi **Save key**. La chiave viene salvata in chiaro nel file locale delle impostazioni.
- Per usare [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) senza chiave, avvia l’agente e spunta **MusicBrainz**. **Test API** cerca “Imagine” e verifica la risposta. Il pannello mostra richieste ed errori HTTP o di lettura della risposta nella sessione, inclusi i test.
- L’agente seleziona una registrazione tra i primi 15 risultati tenendo conto di artista, titolo, versione e album. Cerca i generi della registrazione, poi dell’edizione dell’album e infine dell’artista. Ogni richiesta dista almeno 1,1 secondi dalla precedente. Il timeout include anche le attese. La confidenza visualizzata è una stima basata sulla fonte e sulla corrispondenza dell’album.
- **Try first** indica quale servizio consultare per primo. Se manca una risposta utile, l’agente passa al successivo abilitato. Il timeout per servizio va da 1 a 30 secondi e parte da 6.
- **Refresh cached tags after** imposta la validità dei tag online da 1 a 365 giorni (30 inizialmente). **Reuse cached tags** controlla il riuso della cache dopo la ricerca locale. Con i servizi disattivati, i tag già salvati restano disponibili anche se scaduti. Queste opzioni non aggiornano il catalogo Zenodo.
- Con l’agente fermo, Track EQ continua a usare le regole interne, i generi della sessione Windows e le indicazioni di versione. Il catalogo e la cache restano sul disco.
- **Music Library → Delete All Personal Data** cancella la cache, le associazioni personali e la cronologia delle preferenze. L’operazione è irreversibile. Il catalogo Zenodo e il CSV restano intatti.

## Provare AutoEQ su Linux o in Docker

Su Linux con una sessione grafica, Rust stabile, compilatore C/C++ e librerie grafiche disponibili, avvia `cargo run --locked -p autoeq`. Su Windows puoi forzare la simulazione impostando `AUTOEQ_SIMULATE=1` prima dell’avvio.

Per usare il desktop incluso nel container, installa Docker con Compose ed esegui dalla radice del progetto i due comandi seguenti.

```sh
docker compose up --build -d
docker compose exec autoeq-dev cargo run --locked -p autoeq
```

Apri `http://localhost:6080/vnc.html`, seleziona **Connect** e cambia brano dal **Simulated Spotify Deck**. Per arrestare l’ambiente esegui `docker compose down`. In VS Code puoi anche usare **Reopen in Container** con la [configurazione inclusa](.devcontainer/devcontainer.json).

> **Sicurezza del desktop di sviluppo**
>
> La configurazione Compose pubblica le porte 5900 e 6080 e il server VNC funziona senza password. Usa una macchina isolata o limita entrambe le porte all’interfaccia locale prima di avviare il container su una rete condivisa.

### Verificare il DSP con un file WAV

In **Diagnostics → Local Audio File DSP Tester** seleziona un WAV o genera un segnale di prova. Applica la curva corrente, confronta i livelli RMS e di picco prima e dopo l’elaborazione, osserva lo spettro FFT ed esporta il WAV elaborato. In Docker la cartella del repository è montata in `/workspace`.

## Licenze e attribuzioni

Il codice originale del progetto è distribuito con [licenza MIT](LICENSE). Il [catalogo offline](#catalogo-musicale-offline) deriva dal dataset di Oleg Fostenko, pubblicato su [Zenodo](https://zenodo.org/records/11453410) con licenza [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Le librerie e i font mantengono le rispettive licenze.

Per la versione Windows x64, [LICENZE.txt](winbuild/LICENZE.txt) raccoglie i testi e i riferimenti ai sorgenti delle dipendenze. Prima di preparare una release, esegui `node scripts/windows-licenses.mjs` dalla radice con Cargo disponibile e verifica le variazioni. Lo script usa `Cargo.lock` e il grafo delle dipendenze di AutoEQ per Windows. Le risorse aggiunte a mano richiedono un controllo separato.

La provenienza e la licenza dell’icona `assets/rickroll.ico`, incorporata nell’eseguibile Windows, restano da documentare prima di una nuova distribuzione.

## Sviluppo e verifiche

```sh
cargo build --locked -p autoeq
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
```

Per eseguire gli stessi controlli nel container, anteponi `docker compose exec autoeq-dev` a ogni comando. I test coprono anche le risposte tardive dei servizi, la persistenza della cache, i limiti di guadagno e il caricamento delle configurazioni precedenti. L’integrazione con Spotify Desktop e WASAPI richiede una verifica su Windows.

| Dove intervenire | Codice |
| --- | --- |
| Coordinamento e raccolta asincrona | [Applicazione](crates/app/src/main.rs) · [Agente](crates/app/src/metadata_agent.rs) |
| Catalogo offline | [Importazione CSV](crates/database/examples/import_catalog.rs) · [Ricerca SQLite](crates/database/src/catalog.rs) |
| Analisi del segnale | [Live EQ](crates/app/src/listening.rs) · [Analizzatore FFT](crates/dsp/src/analyzer.rs) |
| Riconoscimento e calcolo della curva | [Metadati](crates/metadata/src/) · [Classificatore](crates/classifier/src/lib.rs) · [Track EQ](crates/classifier/src/metadata_eq.rs) |
| Configurazione e dati locali | [Impostazioni](crates/core/src/config.rs) · [SQLite](crates/database/src/) · [Preset](crates/presets/src/) |
| Audio e integrazione di sistema | [DSP](crates/dsp/src/) · [Audio](crates/audio/src/) · [Spotify](crates/spotify/src/) · [Windows](crates/platform_windows/src/) |
| Interfaccia grafica | [Viste egui](crates/ui/src/views.rs) |

Altri documenti del progetto · [Architettura](ARCHITECTURE.md) · [Roadmap](ROADMAP.md) · [Piano di implementazione](docs/IMPLEMENTATION_PLAN.md) · [Elenco delle funzionalità](docs/FEATURE_CHECKLIST.md)
