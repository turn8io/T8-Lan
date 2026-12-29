//! De map met instellingen, zo geopend dat niemand hem onder ons vandaan wisselt.
//!
//! De map is van de gebruiker, en zonder de dienst draait T8-Lan als beheerder. Een gewoon programma
//! kan de map of een bestand erin vervangen door een koppeling, en dan schrijft T8-Lan als beheerder op
//! een plek die dat programma kiest. Daarom volgen we hier geen enkele koppeling.

use std::fs::{self, File, OpenOptions};
use std::io::{Error, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    GetFinalPathNameByHandleW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GETFINALPATHNAMEBYHANDLE_FLAGS,
};

/// Een ander mag erbij, maar niet wissen of hernoemen zolang wij hem open hebben.
const STAYS: u32 = FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0;

pub struct Folder {
    held: File,
    path: PathBuf,
}

impl Folder {
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        let flags = FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0;
        let held = File::options().read(true).share_mode(STAYS).custom_flags(flags).open(dir)?;
        refuse_link(&held)?;
        // Verder met het echte pad: ook een map hierboven kan een koppeling zijn die later verandert.
        let path = real_path(&held)?;
        Ok(Self { held, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Alleen een lege map kan alsnog een koppeling worden. Met het slot erin is hij niet meer leeg,
    /// dus daarna klopt dit antwoord zolang het slot er is.
    pub fn is_still_plain(&self) -> std::io::Result<()> {
        refuse_link(&self.held)
    }
}

fn real_path(held: &File) -> std::io::Result<PathBuf> {
    let mut text = vec![0u16; 32 * 1024];
    // SAFETY: `held` is open en `text` is een geldige plek voor de uitkomst.
    let size = unsafe {
        GetFinalPathNameByHandleW(HANDLE(held.as_raw_handle()), &mut text, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
    } as usize;
    if size == 0 || size >= text.len() {
        return Err(Error::last_os_error());
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&text[..size])))
}

fn refuse_link(file: &File) -> std::io::Result<()> {
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return Ok(());
    }
    Err(Error::other(say!("dit is een koppeling naar een andere plek", "this is a link to another place")))
}

/// Openen zonder een koppeling te volgen.
fn open_plain(options: &mut OpenOptions, path: &Path) -> std::io::Result<File> {
    let file = options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path)?;
    refuse_link(&file)?;
    Ok(file)
}

pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    open_plain(File::options().read(true), path)?.read_to_end(&mut raw)?;
    Ok(raw)
}

/// Het bestand voor het slot. Het blijft staan zolang iemand het open heeft.
pub fn open_lock(path: &Path) -> std::io::Result<File> {
    open_plain(File::options().create(true).truncate(false).write(true).share_mode(STAYS), path)
}

/// Altijd een nieuw bestand. Komt pas terug als het echt op de schijf staat. Anders kan Windows eerst
/// de naam omzetten en dan de inhoud schrijven, en blijft er bij stroomuitval een leeg bestand over.
pub fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // Staat er een koppeling, dan verdwijnt alleen die. Lukt dit niet, dan zegt het openen waarom.
    let _ = fs::remove_file(path);
    let mut file = open_plain(File::options().write(true).create_new(true), path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
