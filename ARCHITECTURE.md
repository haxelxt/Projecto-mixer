# Architettura di AutoEQ

AutoEQ è un’applicazione desktop Windows in Rust. La sessione multimediale di Spotify fornisce i metadati. Il segnale audio arriva separatamente dal mix di una seconda uscita Windows.

## Percorso audio

```text
Spotify Desktop e altre app assegnate alla sorgente
    ↓
Uscita secondaria fisica o virtuale
    ↓ WASAPI loopback
Campioni stereo float → analisi prima dell’EQ
    ↓
Coda stereo con compensazione della deriva → DSP a dieci bande → controllo del livello
    ↓ WASAPI render
Uscita di ascolto predefinita
```

[NativeBackend](crates/audio/src/native.rs) possiede un thread dedicato alla cattura e alla riproduzione. Gli oggetti COM vivono su quel thread. I client WASAPI lavorano in modalità condivisa, con conversione del formato abilitata e frequenza nominale della sorgente compresa fra 32 e 192 kHz. Gli identificativi dei due endpoint devono essere diversi. Il controllo viene ripetuto prima di aprire gli stream.

La cattura comprende tutte le applicazioni assegnate alla sorgente. Con un monitor HDMI occorre silenziare gli altoparlanti del monitor dai suoi comandi. Si può usare anche un dispositivo di riproduzione virtuale già installato. AutoEQ non installa driver e non modifica il mixer di Windows.

Il [processore](crates/dsp/src/processor.rs) applica preamplificazione, dieci filtri biquad stereo e una protezione dai picchi configurabile. Il bypass esclude filtri, guadagno e protezione dai picchi, mantenendo il collegamento audio. Le transizioni adattive usano una dissolvenza di 100 ms.

Durante una sessione Adaptive attiva, [Auto Headroom](crates/dsp/src/level.rs) confronta l’energia stereo ponderata in ingresso e dopo i filtri, prima del limiter. Il riferimento include il preamp del preset. Ogni 10 ms il processore aggiorna la media esponenziale (circa 250 ms), limita il recupero a +4 dB e tiene conto del picco misurato. Il guadagno segue il valore obiettivo con una costante di tempo di 80 ms. La ponderazione è una stima del livello percepito e non fornisce una misura LUFS.

In Adaptive, Clipping Protection controlla separatamente un limiter stereo sui picchi dei campioni con soglia 0,99, attacco immediato, mantenimento di 20 ms e rilascio di 100 ms. La dashboard legge il guadagno dell’ultimo campione elaborato. Il flag di sessione non viene salvato negli override. Le altre modalità e l’esportazione per Equalizer APO mantengono il calcolo statico del margine sulla curva.

La [coda stereo](crates/audio/src/clock_buffer.rs) è preallocata e conserva i frame finché il renderer ha spazio. Il livello obiettivo di circa 30 ms comprende i frame già consegnati a WASAPI e ancora in attesa di riproduzione. Un ricampionatore a sinc finestrata corregge lentamente la velocità entro ±0,25%. La coda viene svuotata anche quando smettono di arrivare pacchetti. Una sospensione prolungata può comunque superare la capacità dei buffer di Windows.

Il modulo Equalizer APO rimane disponibile per compatibilità e per l’anteprima testuale. Il percorso di ascolto nativo usa WASAPI e il DSP interno.

## Controlli e riproduzione

- [main.rs](crates/app/src/main.rs) carica configurazione, preset e database, sceglie i backend e avvia egui, l’icona di sistema e Tokio.
- [worker.rs](crates/app/src/worker.rs) attende i comandi UI, gli aggiornamenti di Spotify, la scansione degli endpoint e il timer da 250 ms con `tokio::select!`. Il recupero dei metadati resta in corso mentre si elaborano i comandi. Un timeout di un secondo integra le notifiche GSMTC.
- [commands.rs](crates/app/src/worker/commands.rs) gestisce modifiche, configurazione, libreria e operazioni sui file. Le elaborazioni WAV avvengono fuori dal ciclo dei comandi. Le scritture delle impostazioni vengono raggruppate e completate alla chiusura.
- [routing.rs](crates/app/src/worker/routing.rs) conserva in `preferred_device_id` l’ID della sorgente scelta con successo. All’avvio e ogni due secondi controlla gli endpoint e lo stato del thread. Se la sorgente manca o diventa l’uscita predefinita, sospende il collegamento. Quando tornano disponibili due uscite distinte lo ripristina. **Stop routing** cancella la preferenza. Scollegando le cuffie l’ascolto può passare agli altoparlanti.
- [playback.rs](crates/app/src/worker/playback.rs) seleziona la curva e pubblica lo stato. `AppConfig::bypass_for` tiene conto dell’interruttore globale, della modalità Bypass e della preferenza di neutralizzazione durante le pause.
- [Le viste](crates/ui/src/views) separano dashboard ed equalizzatore, libreria, dispositivi e guida iniziale, impostazioni e diagnostica.

## Classificazione e personalizzazione

Il [classificatore](crates/classifier/src/lib.rs) gestisce prima sessioni chiuse, pubblicità e podcast. Per i brani verifica override di traccia e album, regole specifiche del brano e override dell’artista. A parità di ambito cerca prima la chiave esatta e poi la variante normalizzata. La chiave degli album è il titolo in minuscolo.

Quando Metadata EQ è attivo, [il generatore](crates/classifier/src/metadata_eq.rs) combina contesto locale, generi della sessione, indicazioni di versione e tag dei provider. Un override di genere può sostituire la proposta automatica. Segue l’override dell’uscita di ascolto, identificata dall’ID dell’endpoint. Per compatibilità si cerca anche la vecchia etichetta del percorso audio. Gli override personali già scelti conservano la precedenza.

Il risultato porta con sé la curva esatta salvata. Se la curva manca, si carica il preset indicato. L’ID del preset può essere comune a più associazioni. La modalità Manual mantiene la curva selezionata dall’utente.

La modalità Live EQ può derivare una curva da 12 finestre audio quando i metadati sono insufficienti. Adaptive usa finestre da 8192 campioni e aggiorna gradualmente la correzione durante la riproduzione. Le modifiche esplicite e gli override personali sospendono l’adattamento. Lo spettro dell’interfaccia usa una finestra separata da 2048 campioni.

## Stato locale e distribuzione

[AppPaths](crates/platform_windows/src/lib.rs) risolve i percorsi per utente. Configurazione e preset sono in TOML. [SQLite](crates/database/src/lib.rs) gestisce override, cache dei metadati e cronologia. **Save & Bind Override** registra in un’unica transazione l’associazione e i guadagni rispetto alla curva piatta. La libreria mostra fino a 200 eventi recenti. L’esportazione JSON e la cancellazione usano le funzioni del database.

Il catalogo opzionale `data/catalog.sqlite` è distinto dal database personale. L’agente può consultare il catalogo locale, la cache, MusicBrainz e Last.fm secondo le impostazioni. Con `--simulate` l’app usa una playlist e un backend di prova senza aprire dispositivi reali.

Il [workflow Windows](.github/workflows/windows.yml) verifica formattazione, Clippy, test e build ottimizzata. Lo [script di packaging](scripts/package-windows.mjs) produce eseguibile, archivio portatile e hash SHA-256. La pubblicazione è riservata al push di un tag corrispondente alla versione del workspace.
