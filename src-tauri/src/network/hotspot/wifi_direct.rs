//! Het toegangspunt via Wi-Fi Direct. De WinRT-objecten leven op een eigen worker-thread (MTA)
//! die zo lang bestaat als het proces; commando's gaan via een channel.

use super::cards::{up_luids, wait_for_new_wifi_adapter, START_TIMEOUT};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Devices::WiFiDirect::{
    WiFiDirectAdvertisementPublisher, WiFiDirectAdvertisementPublisherStatus as PubStatus,
    WiFiDirectAdvertisementPublisherStatusChangedEventArgs, WiFiDirectError,
};
use windows::Foundation::TypedEventHandler;
use windows::Security::Credentials::PasswordCredential;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

enum Cmd {
    Start {
        ssid: String,
        passphrase: String,
        reply: Sender<Result<String, String>>,
    },
    Stop {
        reply: Sender<()>,
    },
}

/// De verbinding met de worker-thread, die start bij het eerste gebruik.
#[derive(Default)]
pub struct WifiDirect {
    tx: Mutex<Option<Sender<Cmd>>>,
}

impl WifiDirect {
    /// Start het toegangspunt en geef de naam van zijn adapter terug.
    pub fn start(&self, ssid: &str, passphrase: &str) -> Result<String, String> {
        let (reply, rx) = mpsc::channel();
        self.sender()
            .send(Cmd::Start {
                ssid: ssid.to_string(),
                passphrase: passphrase.to_string(),
                reply,
            })
            .map_err(|_| crate::text::unexpected("hotspot"))?;
        rx.recv()
            .map_err(|_| crate::text::unexpected("hotspot"))?
    }

    pub fn stop(&self) {
        let (reply, rx) = mpsc::channel();
        if self.sender().send(Cmd::Stop { reply }).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
    }

    fn sender(&self) -> Sender<Cmd> {
        let mut guard = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            return tx.clone();
        }
        let (tx, rx) = mpsc::channel::<Cmd>();
        let _ = std::thread::Builder::new()
            .name("t8-hotspot".into())
            .spawn(move || worker(rx));
        *guard = Some(tx.clone());
        tx
    }
}

fn worker(rx: mpsc::Receiver<Cmd>) {
    // SAFETY: eenmalige WinRT-initialisatie op deze thread; nooit ge-uninitialize-d
    // omdat de thread zo lang leeft als het proces.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut publisher: Option<WiFiDirectAdvertisementPublisher> = None;
    for cmd in rx {
        match cmd {
            Cmd::Start {
                ssid,
                passphrase,
                reply,
            } => {
                if let Some(p) = publisher.take() {
                    let _ = p.Stop();
                }
                let result = start_publisher(&ssid, &passphrase);
                let _ = match result {
                    Ok((p, adapter_name)) => {
                        publisher = Some(p);
                        reply.send(Ok(adapter_name))
                    }
                    Err(e) => reply.send(Err(e)),
                };
            }
            Cmd::Stop { reply } => {
                if let Some(p) = publisher.take() {
                    let _ = p.Stop();
                }
                let _ = reply.send(());
            }
        }
    }
}

fn start_publisher(
    ssid: &str,
    passphrase: &str,
) -> Result<(WiFiDirectAdvertisementPublisher, String), String> {
    let up_before = up_luids();

    let publisher = WiFiDirectAdvertisementPublisher::new().map_err(winrt_err)?;
    let adv = publisher.Advertisement().map_err(winrt_err)?;
    adv.SetIsAutonomousGroupOwnerEnabled(true).map_err(winrt_err)?;
    let legacy = adv.LegacySettings().map_err(winrt_err)?;
    legacy.SetIsEnabled(true).map_err(winrt_err)?;
    legacy.SetSsid(&HSTRING::from(ssid)).map_err(winrt_err)?;
    let cred = PasswordCredential::new().map_err(winrt_err)?;
    cred.SetPassword(&HSTRING::from(passphrase)).map_err(winrt_err)?;
    legacy.SetPassphrase(&cred).map_err(winrt_err)?;

    // De foutreden (radio uit, adapter bezet) komt alleen via het StatusChanged-event.
    let last_error: Arc<Mutex<Option<WiFiDirectError>>> = Arc::new(Mutex::new(None));
    {
        let last_error = Arc::clone(&last_error);
        let handler = TypedEventHandler::<
            WiFiDirectAdvertisementPublisher,
            WiFiDirectAdvertisementPublisherStatusChangedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                if let Ok(err) = args.Error() {
                    if let Ok(mut g) = last_error.lock() {
                        *g = Some(err);
                    }
                }
            }
            Ok(())
        });
        let _ = publisher.StatusChanged(&handler);
    }

    publisher.Start().map_err(winrt_err)?;

    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        match publisher.Status().map_err(winrt_err)? {
            PubStatus::Started => break,
            PubStatus::Aborted => {
                let reason = last_error.lock().ok().and_then(|g| *g);
                return Err(match reason {
                    Some(WiFiDirectError::RadioNotAvailable) => {
                        say!(
                            "WiFi staat uit, of deze kaart kan geen hotspot zijn. Zet WiFi aan of kies een andere kaart.",
                            "WiFi is off, or this card cannot be a hotspot. Switch WiFi on or choose another card."
                        )
                    }
                    Some(WiFiDirectError::ResourceInUse) => {
                        say!(
                            "De WiFi-kaart is bezet. Zet de mobiele hotspot van Windows uit en probeer het opnieuw.",
                            "The WiFi card is busy. Switch off the Windows mobile hotspot and try again."
                        )
                    }
                    _ => super::not_started(),
                });
            }
            _ => {
                if Instant::now() > deadline {
                    let _ = publisher.Stop();
                    return Err(super::not_started());
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }

    match wait_for_new_wifi_adapter(&up_before, "wi-fi direct") {
        Ok(name) => Ok((publisher, name)),
        Err(e) => {
            let _ = publisher.Stop();
            Err(e)
        }
    }
}

fn winrt_err(e: windows::core::Error) -> String {
    let e = e.message();
    say!(
        "De hotspot starten lukte niet. Controleer of WiFi aan staat, of kies een andere WiFi-kaart. ({e})",
        "Could not start the hotspot. Check that WiFi is switched on, or choose another WiFi card. ({e})"
    )
}
