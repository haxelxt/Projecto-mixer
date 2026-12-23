# AutoEQ · Projecto-mixer

AutoEQ è un equalizzatore a 10 bande per Windows. Riconosce il brano in riproduzione su Spotify Desktop senza credenziali API e regola l’audio in base ai metadati. Se mancano dati, Live EQ può analizzare il segnale audio.

## Avvio su Windows

Servono **due uscite audio distinte**. AutoEQ elabora tutto il suono della seconda uscita e lo riproduce su quella predefinita.

1. Imposta le cuffie come uscita predefinita. In **Impostazioni → Sistema → Audio → Mixer volume**, assegna Spotify alla seconda uscita, ad esempio un monitor HDMI. Per evitare il doppio ascolto, silenzia il monitor dai suoi comandi lasciando attivo il volume di Windows.
2. Apri `winbuild\AutoEQ.exe`. A ogni avvio, in **Audio Devices**, seleziona **Use as source** sulla seconda uscita.
3. Riproduci un brano a volume basso. In **Dashboard** verifica il titolo, la modalità **Auto** e lo stato **EQ ON**.

Per tornare all’ascolto diretto, premi **Stop routing** e ripristina l’uscita di Spotify nel mixer di Windows.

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

[Architettura](ARCHITECTURE.md) · [Roadmap](ROADMAP.md)

## Licenze

Il codice è distribuito con [licenza MIT](LICENSE). Il catalogo deriva dal [dataset di Oleg Fostenko](https://zenodo.org/records/11453410) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Consulta le [licenze delle dipendenze Windows](winbuild/LICENZE.txt).

Prima di ridistribuire l’eseguibile, documenta la provenienza e la licenza di `assets/rickroll.ico`.
