# Rickroll AutoEQ · Projecto-mixer

Rickroll AutoEQ è un equalizzatore a 10 bande per Windows. Riconosce il brano in riproduzione su Spotify Desktop senza credenziali API e regola l’audio in base ai metadati. Se mancano dati, Live EQ può analizzare il segnale audio.

## Avvio su Windows

Estrai il pacchetto ZIP di Rickroll AutoEQ per Windows x64 mantenendo la sottocartella `data`. Per compilare dal repository segui la sezione Sviluppo.

Servono **due uscite audio distinte**. Rickroll AutoEQ elabora tutto il suono della seconda uscita e lo riproduce su quella predefinita.

1. Imposta le cuffie come uscita predefinita. In **Impostazioni → Sistema → Audio → Mixer volume**, assegna Spotify alla seconda uscita, ad esempio un monitor HDMI o un cavo audio virtuale già installato. Per evitare il doppio ascolto, silenzia il monitor dai suoi comandi lasciando attivo il volume di Windows.
2. Apri `Rickroll-AutoEQ.exe` e scegli la seconda uscita nella guida iniziale. Per riaprirla usa **Audio Devices → Setup guide**.
3. Riproduci un brano a volume basso. In **Dashboard** verifica il titolo, la modalità **Auto** e lo stato **EQ ON**.

Rickroll AutoEQ ricorda la sorgente e segue l’uscita predefinita di Windows. **Se scolleghi le cuffie, l’audio può passare agli altoparlanti.** Quando la sorgente manca o coincide con l’uscita predefinita, Rickroll AutoEQ aspetta che siano di nuovo disponibili due uscite distinte.

Per cancellare la sorgente salvata e tornare all’ascolto diretto, premi **Stop routing** e ripristina l’uscita di Spotify nel mixer di Windows.

## Volume in Adaptive

Durante l’adattamento, **Auto Headroom** avvicina il volume percepito a quello in ingresso e regola il margine in base ai picchi del brano. **Clipping Protection** limita i picchi su entrambi i canali. Entrambe le opzioni sono attive per impostazione predefinita. Con registrazioni già vicine al livello massimo, la protezione può ancora ridurre il volume.

**Live gain** indica il guadagno complessivo di preamp, compensazione e limiter. Il grafico mostra separatamente le correzioni delle bande. Per confrontare Adaptive con **EQ OFF**, ascolta lo stesso passaggio a volume di sistema invariato e attendi che Adaptive mostri **Live**. Un override personale sospende l’adattamento.

## Catalogo offline

Se dopo il clone `winbuild/data/catalog.sqlite` è di pochi byte, installa Git LFS ed esegui `git lfs pull` dalla radice del progetto.

In **Settings → Metadata agent**, avvia l’agente con **Start** se è fermo e attiva **Check the offline catalog first**. Per usare solo dati locali, disattiva **MusicBrainz** e **Last.fm**.

## Sviluppo

Installa [Rust stabile](https://rustup.rs/) e, su Windows, gli strumenti C++ di Visual Studio per MSVC. Per usare il catalogo dai sorgenti, copia `winbuild/data/catalog.sqlite` in `data/catalog.sqlite`.

| Operazione | Comando |
| --- | --- |
| Avvio | `cargo run --locked -p autoeq` |
| Simulazione senza modificare l’audio di sistema | `cargo run --locked -p autoeq -- --simulate` |
| Test | `cargo test --locked --workspace` |

Per creare il pacchetto su Windows x64 con Node.js e Git LFS, esegui `node scripts/package-windows.mjs`. Trovi l’eseguibile, lo ZIP con il catalogo e i checksum in `winbuild/`. Il [workflow Windows](.github/workflows/windows.yml) prepara gli artefatti a ogni build e pubblica su [GitHub Releases](https://github.com/haxelxt/Projecto-mixer/releases) solo al push di un tag di versione corrispondente a Cargo.toml.

[Architettura](ARCHITECTURE.md) · [Roadmap](ROADMAP.md)

## Licenze

Il codice è distribuito con [licenza MIT](LICENSE). Il catalogo deriva dal [dataset di Oleg Fostenko](https://zenodo.org/records/11453410) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Consulta le [licenze delle dipendenze Windows](winbuild/LICENZE.txt).


