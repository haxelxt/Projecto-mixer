//! Build the offline metadata catalogue from Zenodo 11453410, v1.
use autoeq_database::catalog::{Catalog, key};
use rusqlite::{Connection, params};
use serde::Deserialize;
use std::{
    collections::HashMap,
    error::Error,
    io::{Read, Seek},
    path::Path,
};

#[derive(Deserialize)]
struct Track {
    track_id: String,
    track_artists: String,
    artist_followers: String,
    artist_popularity: String,
    name: String,
    album_name: String,
    duration_ms: Option<f64>,
    genres: String,
    acousticness: Option<f64>,
    speechiness: Option<f64>,
    energy: Option<f64>,
    danceability: Option<f64>,
}

// Within this snapshot the same artist often has a stable combination of all
// three fields. Never infer from follower counts alone or conflicting credits.
impl Track {
    fn profile(&self) -> Option<(&str, &str, &str)> {
        (self.artist_followers.parse::<f64>().ok()? >= 10000.0
            && !self.artist_popularity.is_empty()
            && self.genres.len() > 2)
            .then_some((
                &self.artist_followers,
                &self.artist_popularity,
                &self.genres,
            ))
    }
}

fn import(mut reader: impl Read + Seek, conn: &mut Connection) -> Result<(), Box<dyn Error>> {
    let mut credits = HashMap::new();
    for record in csv::Reader::from_reader(&mut reader).deserialize::<Track>() {
        let t = record?;
        if t.track_artists.trim().is_empty() || t.name.trim().is_empty() {
            continue;
        }
        if let Some((followers, popularity, genres)) = t.profile() {
            let artist = key(&t.track_artists);
            let title = key(&t.name);
            let (credit, first, confirmed) = credits
                .entry((
                    followers.to_owned(),
                    popularity.to_owned(),
                    genres.to_owned(),
                ))
                .or_insert_with(|| (artist.clone(), title.clone(), false));
            if artist != *credit {
                credit.clear();
            }
            if title != *first {
                *confirmed = true;
            }
        }
    }
    reader.rewind()?;
    let tx = conn.transaction()?;
    tx.execute_batch(
        "CREATE TABLE catalog_info(version INTEGER, tracks INTEGER);
         CREATE TABLE tracks(id TEXT, artist TEXT, title TEXT, album TEXT, duration REAL,
            genres TEXT, acousticness REAL, speechiness REAL, energy REAL, danceability REAL, inferred INTEGER);"
    )?;
    let mut insert = tx.prepare("INSERT INTO tracks VALUES (?,?,?,?,?,?,?,?,?,?,?)")?;
    let mut total = 0;
    let mut count = 0;
    let mut credited = 0;
    let mut estimated = 0;
    for record in csv::Reader::from_reader(reader).deserialize::<Track>() {
        let t = record?;
        total += 1;
        let mut artist = key(&t.track_artists);
        let mut inferred = false;
        if artist.is_empty()
            && t.profile().is_some()
            && let Some((credit, _, true)) =
                credits.get(&(t.artist_followers, t.artist_popularity, t.genres.clone()))
            && !credit.is_empty()
        {
            artist.clone_from(credit);
            inferred = true;
        }
        let title = key(&t.name);
        let album = key(&t.album_name);
        let duration = t.duration_ms.filter(|ms| *ms > 0.0).map(|ms| ms / 1000.0);
        if title.is_empty()
            || (artist.is_empty() && (album.is_empty() || (album == title && duration.is_none())))
        {
            continue;
        }
        let genres = t
            .genres
            .trim_matches(['[', ']'])
            .split(',')
            .map(|s| s.trim().trim_matches(['\'', '"']))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("|");
        insert.execute(params![
            t.track_id,
            artist,
            title,
            album,
            duration,
            genres,
            t.acousticness,
            t.speechiness,
            t.energy,
            t.danceability,
            inferred
        ])?;
        count += 1;
        credited += i32::from(!artist.is_empty());
        estimated += i32::from(inferred);
    }
    drop(insert);
    if count == 0 {
        return Err("No usable recordings".into());
    }
    tx.execute_batch("CREATE INDEX track_title ON tracks(title,artist);")?;
    tx.execute("INSERT INTO catalog_info VALUES(1,?)", [count])?;
    tx.commit()?;
    println!(
        "CSV rows: {total}, indexed: {count}, with artist: {credited} (estimated: {estimated}), album only: {}",
        count - credited
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let source = std::fs::File::open("data/tracks.csv")?;
    let output = Path::new("data/catalog.sqlite");
    let temp = Path::new("data/catalog.sqlite.building");
    std::fs::File::create_new(temp)?;
    let build = || -> Result<(), Box<dyn Error>> {
        let mut conn = Connection::open(temp)?;
        import(source, &mut conn)?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(check.into());
        }
        drop(conn);
        let catalog = Catalog::open(temp)?;
        println!("Verified {} tracks", catalog.tracks);
        drop(catalog);
        std::fs::rename(temp, output)?;
        Ok(())
    };
    let result = build();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

#[test]
fn import_and_match() -> Result<(), Box<dyn Error>> {
    let rows = r#"track_id,track_artists,artist_followers,artist_popularity,name,album_name,duration_ms,genres,acousticness,speechiness,energy,danceability
1,"A, B",12000,60,Song,Studio,120000,"['indie pop', 'rock']",0.95,,0.4,
2,"A, B",12000,60,Other,Studio,,"['indie pop', 'rock']",,,,
3,,12000,60,Third,Three,,"['indie pop', 'rock']",,,,
4,,34,20,Anonymous,Live,120000,['jazz'],,,,
5,,34,20,Duplicate,One,,['jazz'],,,,
6,,34,20,Duplicate,One,,['rock'],,,,
7,Alpha,30000,50,Known,Two,,['rock'],,,,
8,Beta,30000,50,Also Known,Two,,['rock'],,,,
9,,30000,50,Collision,Two,,['rock'],,,,
10,,12000,60,Third,Three,,"['indie pop', 'rock']",,,,
11,,12000,60,Third,Three,,"['indie pop', 'rock']",,,,
"#;
    let path = std::env::temp_dir().join(format!("autoeq-catalog-{}.sqlite", std::process::id()));
    std::fs::File::create_new(&path)?;
    let mut conn = Connection::open(&path)?;
    import(std::io::Cursor::new(rows), &mut conn)?;
    drop(conn);
    let cat = Catalog::open(&path)?;
    assert_eq!(cat.tracks, 11);
    let found = cat
        .lookup(" A,   B ", "SONG", "Studio", 120.0)?
        .ok_or("no direct match")?;
    assert_eq!(found.tags, ["indie pop", "rock", "acoustic"]);
    assert!(cat.lookup("A, B", "Song", "Studio", 126.0)?.is_none());
    assert!(
        cat.lookup("A, B", "Song (Live)", "Studio", 120.0)?
            .is_none()
    );
    assert!(
        cat.lookup("A, B", "Third", "", 0.0)?
            .ok_or("no estimated artist")?
            .provider_name
            .contains("estimated")
    );
    assert!(cat.lookup("Alpha", "Collision", "", 0.0)?.is_none());
    assert!(cat.lookup("X", "Anonymous", "", 120.0)?.is_none());
    assert!(cat.lookup("X", "Anonymous", "Live", 120.0)?.is_some());
    assert!(cat.lookup("X", "Duplicate", "One", 0.0)?.is_none());
    drop(cat);
    std::fs::remove_file(path)?;
    Ok(())
}
