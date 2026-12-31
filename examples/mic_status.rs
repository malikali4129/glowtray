use windows::{
    Win32::{
        Media::Audio::{Endpoints::*, *},
        System::Com::*,
    },
    core::{Interface, Result},
};
fn main() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            println!(
                "Default {:?} {}",
                role,
                en.GetDefaultAudioEndpoint(eCapture, role)?
                    .GetId()?
                    .to_string()
                    .unwrap()
            );
        }
        let devices = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let d = devices.Item(i)?;
            println!("Input {}", d.GetId()?.to_string().unwrap());
            let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None)?;
            println!(
                "muted {:?} volume {}",
                v.GetMute()?,
                v.GetMasterVolumeLevelScalar()?
            );
            let m: IAudioSessionManager2 = d.Activate(CLSCTX_ALL, None)?;
            let sessions = m.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let sess: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                if std::env::args()
                    .any(|a| a == sess.GetProcessId().unwrap_or_default().to_string())
                {
                    println!("GlowTray session {:?}", sess.GetState()?);
                }
            }
            let meter: IAudioMeterInformation = d.Activate(CLSCTX_ALL, None)?;
            let mut peak = 0f32;
            for _ in 0..30 {
                peak = peak.max(meter.GetPeakValue()?);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            println!("Peak {}", peak);
        }
        Ok(())
    }
}
