//! Installation de VB-Cable en un clic.
//!
//! VB-Cable est un pilote noyau : il ne peut pas être « portable », et sa licence
//! interdit de le redistribuer dans rLine. On le télécharge donc depuis le site
//! officiel, on vérifie la signature Authenticode de VB-Audio, puis on lance
//! l'installation silencieuse (`-i -h`) avec élévation (UAC).
//!
//! Tout passe par PowerShell (présent sur Windows 10/11) : aucune dépendance HTTP
//! ou zip supplémentaire dans le binaire.

use std::os::windows::process::CommandExt;
use std::process::Command;

const PACK_URL: &str = "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip";
/// Sujet du certificat de signature de VB-Audio (Vincent Burel).
const SIGNER: &str = "BUREL VINCENT";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn script() -> String {
    format!(
        r#"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$dir = Join-Path $env:TEMP ('rline-vbcable-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
try {{
  $zip = Join-Path $dir 'pack.zip'
  Invoke-WebRequest -UseBasicParsing -Uri '{PACK_URL}' -OutFile $zip
  Expand-Archive -Path $zip -DestinationPath $dir -Force
  $setup = Join-Path $dir 'VBCABLE_Setup_x64.exe'
  $sig = Get-AuthenticodeSignature $setup
  if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch '{SIGNER}') {{
    throw "signature VB-Audio invalide ($($sig.Status))"
  }}
  $p = Start-Process -FilePath $setup -ArgumentList '-i','-h' -Verb RunAs -Wait -PassThru
  if ($p.ExitCode -ne 0) {{ throw "installeur VB-Cable terminé avec le code $($p.ExitCode)" }}
  Write-Output 'OK'
}} finally {{
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
}}
"#
    )
}

/// Bloquant (téléchargement + installation) : à appeler hors du thread UI.
pub fn install() -> Result<(), String> {
    log::info!("installation de VB-Cable depuis {PACK_URL}");
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script()])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("PowerShell introuvable : {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if out.status.success() && stdout.contains("OK") {
        log::info!("VB-Cable installé");
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        // Refus de l'UAC : message clair plutôt que l'erreur brute.
        let msg = if err.contains("annul") || err.contains("canceled") || err.contains("cancelled") {
            "installation annulée (autorisation administrateur refusée)".to_string()
        } else {
            err.lines().find(|l| !l.trim().is_empty()).unwrap_or("échec inconnu").trim().to_string()
        };
        log::warn!("échec de l'installation de VB-Cable : {msg}");
        Err(msg)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_checks_signature_and_uses_official_url() {
        let s = super::script();
        assert!(s.contains("https://download.vb-audio.com/"));
        assert!(s.contains("Get-AuthenticodeSignature"));
        assert!(s.contains("-Verb RunAs"));
    }
}
