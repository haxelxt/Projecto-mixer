# AutoEQ · Projecto-mixer

AutoEQ è un equalizzatore a 10 bande scritto in Rust. Su Windows riconosce il brano in riproduzione su Spotify Desktop attraverso i controlli multimediali di sistema (GSMTC) e applica la curva tramite WASAPI e il DSP interno. Per riconoscere il brano non servono credenziali API di Spotify.

**Track EQ** calcola una curva per il brano corrente combinando genere, tag e indicazioni sulla versione. L’app può lavorare offline. Se abiliti i servizi online, l’agente cerca informazioni aggiuntive in background mentre la riproduzione prosegue.

> **Ambito dell’effetto audio**
>
> AutoEQ elabora il mix di una seconda uscita Windows e lo riproduce sul dispositivo predefinito. Occorrono due uscite distinte. I flussi protetti o esclusivi possono essere esclusi dalla cattura.

## Primo avvio su Windows

Se hai AutoEQ.exe puoi avviarlo direttamente e seguire i punti 2, 4 e 5. Rust e npm servono solo per lo sviluppo.

1. Installa [Rust stabile](https://rustup.rs/) con supporto all’edizione 2024 e gli strumenti di compilazione C++ di Visual Studio per il target MSVC.
2. Imposta le cuffie come uscita predefinita. In **Impostazioni > Sistema > Audio > Mixer volume** assegna Spotify e le altre app da equalizzare a una seconda uscita, per esempio un monitor HDMI. Per evitare il doppio ascolto, silenzia fisicamente gli altoparlanti del monitor lasciando attivo il volume Windows.
3. Dalla radice del repository avvia AutoEQ con il comando seguente.

```powershell
cargo run --locked -p autoeq
```

4. In **Audio Devices** premi **Use as source** sulla seconda uscita. Controlla il percorso indicato e inizia a volume basso. Ripeti la selezione a ogni avvio. **Stop routing** interrompe il flusso. Per tornare alla riproduzione diretta ripristina le uscite delle app nel mixer Windows.
5. Avvia un brano in Spotify Desktop. Nella **Dashboard** verifica il titolo, la modalità **Auto**, lo stato **EQ ON** e i criteri usati per la curva.

Per confrontare il risultato con il suono originale usa **Bypass**. Per riportare a zero il contributo di AutoEQ puoi anche scegliere **Audio Devices → Restore Neutral EQ**.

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
    D <-->|Lettura e salvataggio| E[("Cache SQLite")]
    D -->|Se richiesto dalle impostazioni| F["MusicBrainz e Last.fm in ordine configurabile"]
    F -->|Generi e tag| D
    C --> G{"Come scegliere la curva?"}
    G -->|Preferenza applicabile| H["Curva salvata"]
    G -->|Track EQ attivo| I["Calcolo dei 10 guadagni"]
    G -->|Track EQ disattivato| J["Selezione del preset"]
    D -.->|Aggiornamento per il solo brano corrente| G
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
| Maximum boost or cut | ±3 dB | Limita il guadagno di ogni banda prima dell’intensità globale |
| Intensity, nella barra inferiore | 80% | Scala l’intera curva |

**Esempio.** Per confrontare una registrazione in studio con una versione dal vivo, lascia invariati i pesi di genere e tag. Porta **Version** a zero per escludere l’indicazione `(Live)`, poi ripristinalo a 1,00 e confronta le curve. Se le alte sono troppo presenti, riduci **Air**. Per attenuare tutta la correzione usa **Intensity**.

### Come vengono calcolati i guadagni

Il motore considera una sola volta ogni descrittore riconosciuto. Combina i contributi su quattro regioni sovrapposte, centrate a 63 Hz, 315 Hz, 2,4 kHz e 11 kHz. Calcola poi il guadagno alle dieci frequenze dell’equalizzatore, da 31 Hz a 16 kHz. La compensazione automatica del preamplificatore stima il margine necessario per ridurre il rischio di clipping.

La confidenza indica quanto il motore considera affidabile la fonte. Track EQ usa anche i generi disponibili nella sessione multimediale Windows. Se mancano descrittori validi, in Dashboard premi **Enable Auto Track EQ** e scegli la sorgente in **Audio Devices**. Live EQ misura 12 finestre audio prima dei filtri, esclude il silenzio e corregge il bilanciamento fino a 2 dB per banda. Analizza tutto il mix della sorgente, senza assegnare un genere al brano. La curva resta stabile fino al cambio di brano o alla disponibilita di metadati validi.

### Modalità e preferenze

- **Auto** e **Personal** condividono il calcolo Track EQ. Le associazioni riconosciute per brano, album o artista mantengono la curva salvata. Personal non apprende ancora automaticamente dai ritocchi.
- **Manual** permette di regolare direttamente le bande e il preamplificatore. **Bypass** esclude la correzione.
- **Adaptive** è riservata alla futura elaborazione dinamica all’interno del brano.
- **Presets** contiene [38 profili integrati](assets/presets/). Con una curva generata attiva, **Export Track EQ** la salva in TOML o JSON. Per richiamare una curva su un brano specifico usa **Save Preset / Override → Save & Bind Override** e scegli l’ambito del brano.

## Agente, cache e privacy

In **Settings → Metadata agent** puoi controllare la raccolta separatamente dal calcolo della curva.

- La raccolta locale è attiva per impostazione predefinita. SQLite conserva artista, titolo e album nella chiave della cache e, quando disponibili, generi, tag, fonte e confidenza. L’agente salta pubblicità, podcast e brani privi di titolo o artista.
- **Start** avvia la raccolta anche sul brano corrente. **Stop** annulla la ricerca e conserva la cache. La scelta resta valida al riavvio.
- **MusicBrainz** e **Last.fm** sono disattivati inizialmente. Se li abiliti, ricevono artista e titolo. MusicBrainz riceve anche l’album, se disponibile. Per Last.fm inserisci la chiave API e premi **Save key**. La chiave viene salvata in chiaro nel file locale delle impostazioni.
- Per usare [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API) senza chiave, avvia l’agente e spunta **MusicBrainz**. **Test API** cerca “Imagine” e verifica la risposta. Il pannello mostra richieste ed errori HTTP o di lettura della risposta nella sessione, inclusi i test.
- L’agente seleziona una registrazione tra i primi 15 risultati tenendo conto di artista, titolo, versione e album. Cerca i generi della registrazione, poi dell’edizione dell’album e infine dell’artista. Ogni richiesta dista almeno 1,1 secondi dalla precedente. Il timeout include anche le attese. La confidenza visualizzata è una stima basata sulla fonte e sulla corrispondenza dell’album.
- **Try first** indica quale servizio consultare per primo. Se manca una risposta utile, l’agente passa al successivo abilitato. Il timeout per servizio va da 1 a 30 secondi e parte da 6.
- **Refresh cached tags after** imposta la validità dei tag da 1 a 365 giorni (30 inizialmente). L’agente aggiorna i dati al successivo ascolto e recupera quelli precedenti se la ricerca fallisce. Disattiva **Reuse cached tags** per ripetere la ricerca a ogni cambio di brano.
- I risultati già salvati restano disponibili offline. Disattivando la raccolta, Track EQ usa solo regole interne e indicazioni di versione. La cache rimane sul disco.
- **Music Library → Delete All Personal Data** cancella anche la cache, le associazioni personali e la cronologia delle preferenze. L’operazione è irreversibile.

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

## Sviluppo e verifiche

```sh
cargo build --locked -p autoeq
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

Per eseguire gli stessi controlli nel container, anteponi `docker compose exec autoeq-dev` a ogni comando. I test coprono anche le risposte tardive dei servizi, la persistenza della cache, i limiti di guadagno e il caricamento delle configurazioni precedenti. L’integrazione con Spotify Desktop e WASAPI richiede una verifica su Windows.

| Dove intervenire | Codice |
| --- | --- |
| Coordinamento e raccolta asincrona | [Applicazione](crates/app/src/main.rs) · [Agente](crates/app/src/metadata_agent.rs) |
| Riconoscimento e calcolo della curva | [Metadati](crates/metadata/src/) · [Classificatore](crates/classifier/src/lib.rs) · [Track EQ](crates/classifier/src/metadata_eq.rs) |
| Configurazione e dati locali | [Impostazioni](crates/core/src/config.rs) · [SQLite](crates/database/src/) · [Preset](crates/presets/src/) |
| Audio e integrazione di sistema | [DSP](crates/dsp/src/) · [Audio](crates/audio/src/) · [Spotify](crates/spotify/src/) · [Windows](crates/platform_windows/src/) |
| Interfaccia grafica | [Viste egui](crates/ui/src/views.rs) |

Altri documenti del progetto · [Architettura](ARCHITECTURE.md) · [Roadmap](ROADMAP.md) · [Piano di implementazione](docs/IMPLEMENTATION_PLAN.md) · [Elenco delle funzionalità](docs/FEATURE_CHECKLIST.md)
