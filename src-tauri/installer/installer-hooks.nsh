; T8-Lan installer hooks
;
; Tauri 2's NSIS template calls these macros at fixed lifecycle points.
;
; Het hulpdeel: T8-Lan-hulp.exe is een dienst van Windows die de netwerkkaart wijzigt, zodat T8-Lan
; zelf geen beheerder hoeft te zijn (src/helper/). De dienst zetten, stoppen en weghalen doet dat
; programma zelf; de installer roept het aan met --install, --stop of --remove. Lukt het zetten niet,
; dan werkt T8-Lan met de beheerdersvraag van Windows, zoals t/m v0.6.3.
;
; Autostart: `T8-Lan.exe --register-autostart` regelt het, zodat T8-Lan ook meestart als de gebruiker
; het na de installatie niet meteen opent. Met de dienst is dat een regel in de Run-sleutel van de
; gebruiker, zonder de dienst een taak met de hoogste rechten (src/autostart.rs). T8-Lan zet het
; bij elke start opnieuw, zolang het in de instellingen aan staat.

; Systeemprogramma's altijd met het volle pad: op naam zoekt Windows eerst in de map van de
; installer (vaak Downloads), en die draait als beheerder.

; Stop de dienst (--stop) of haal hem weg (--remove), en wis daarna zijn bestand. De dienst zet eerst
; de netwerkkaart terug; dat mag even duren. Het bestand gaat meteen weg, zodat niemand de dienst weer
; start terwijl de installer bezig is. Lukt het niet, dan kan de gebruiker het opnieuw proberen of
; stoppen; er is dan nog geen bestand vervangen.
!macro T8_HULPDEEL_WEG WOORD
  ${DoWhile} ${FileExists} "$INSTDIR\T8-Lan-hulp.exe"
    nsExec::ExecToLog /TIMEOUT=150000 '"$INSTDIR\T8-Lan-hulp.exe" ${WOORD}'
    Pop $0
    ${If} $0 == 0
      ; Net gestopt houdt Windows het bestand nog even vast.
      ${For} $1 1 20
        Delete "$INSTDIR\T8-Lan-hulp.exe"
        ${IfNot} ${FileExists} "$INSTDIR\T8-Lan-hulp.exe"
          ${ExitFor}
        ${EndIf}
        Sleep 250
      ${Next}
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\T8-Lan-hulp.exe"
    ${AndIf} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(t8HelperBusy)" /SD IDCANCEL IDCANCEL`
      Abort
    ${EndIf}
  ${Loop}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Een draaiende instance stoppen, anders kan de exe niet overschreven worden. Dekt ook
  ; de oude binary-naam (t8-lan.exe, t/m v0.2.0): taskkill matcht hoofdletterongevoelig.
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /IM "T8-Lan.exe" /F'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /IM "t8-lan.exe" /F'
  Pop $0
  ; Bij het bijwerken: het hulpdeel stil en zijn bestand vrij, voor er iets anders wijzigt.
  !insertmacro T8_HULPDEEL_WEG "--stop"
  ; De starttaak van een oudere versie opruimen; hieronder wordt starten met Windows opnieuw gezet.
  nsExec::ExecToLog '"$SYSDIR\schtasks.exe" /Delete /TN "T8-Lan" /F'
  Pop $0
  ; Stond T8-Lan in een zelfgekozen map (kon t/m v0.6.1), dan verhuist het naar Program Files.
  ; Alleen onze eigen twee bestanden weg, en de map alleen als die daarna leeg is.
  ${If} $PreviousInstallDir != ""
  ${AndIf} $PreviousInstallDir != $INSTDIR
    Delete "$PreviousInstallDir\T8-Lan.exe"
    Delete "$PreviousInstallDir\uninstall.exe"
    RMDir "$PreviousInstallDir"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; NTFS is hoofdletterongevoelig maar hoofdletterbewarend: bij een upgrade over een oude
  ; installatie (t8-lan.exe, t/m v0.2.0) houdt het overschreven bestand de oude naam, en
  ; dan staat in Taakbeheer nog "t8-lan.exe". Een rename naar dezelfde naam met de juiste
  ; hoofdletters lost dat op; bij een verse installatie doet dit niets.
  Rename "$INSTDIR\t8-lan.exe" "$INSTDIR\T8-Lan.exe"

  ; Draaide de DHCP-server of hotspot nog toen we T8-Lan stopten, dan staat de netwerkkaart nog op
  ; dat adres. Nu terug, want of T8-Lan hierna start is de keuze van de gebruiker.
  nsExec::ExecToLog /TIMEOUT=60000 '"$INSTDIR\T8-Lan.exe" --restore'
  Pop $0

  DetailPrint "T8-Lan: hulpdeel plaatsen..."
  nsExec::ExecToLog /TIMEOUT=60000 '"$INSTDIR\T8-Lan-hulp.exe" --install'
  Pop $0
  ${If} $0 == 0
    DetailPrint "T8-Lan: hulpdeel geplaatst; T8-Lan start zonder beheerdersrechten met Windows."
    ; Als de aangemelde gebruiker en niet als de beheerder die de installer toestond: dat kan een
    ; ander account zijn, en de regel hoort bij wie T8-Lan gebruikt. Is er niemand aangemeld, dan
    ; doet T8-Lan het bij de eerste start.
    nsis_tauri_utils::RunAsUser "$INSTDIR\T8-Lan.exe" "--register-autostart"
  ${Else}
    DetailPrint "T8-Lan: WAARSCHUWING - hulpdeel niet geplaatst (exit $0). T8-Lan vraagt nu bij het starten om een beheerder."
    nsExec::ExecToLog '"$INSTDIR\T8-Lan.exe" --register-autostart'
    Pop $0
    ${If} $0 != 0
      DetailPrint "T8-Lan: WAARSCHUWING - starten met Windows niet ingesteld (exit $0). T8-Lan probeert het opnieuw bij de eerste start."
    ${EndIf}
  ${EndIf}

  ; Firewallregel: de netwerkscan (SADP/ONVIF-multicast) en de DHCP-server (UDP 67)
  ; luisteren op inkomend verkeer, en dat is allemaal UDP; T8-Lan luistert nergens op TCP.
  ; Daarom alleen UDP: een ingang die er later per ongeluk bij komt, staat dan niet open.
  ; Door hier vooraf een inbound-allow-regel te zetten,
  ; krijgt de monteur nooit de Windows Firewall-prompt te zien. Eerst opruimen om dubbele
  ; regels te vermijden.
  DetailPrint "T8-Lan: firewallregel aanmaken..."
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="T8-Lan"'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="T8-Lan" dir=in action=allow program="$INSTDIR\T8-Lan.exe" protocol=udp enable=yes profile=any'
  Pop $0

  ; We willen nooit een bureaublad-snelkoppeling - verwijder hem als die is gemaakt.
  Delete "$DESKTOP\T8-Lan.lnk"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Van een dienst die zichzelf weghaalde (src/helper/host.rs, leave).
  Delete "$INSTDIR\T8-Lan-hulp.oud"
  ; Stop de lopende T8-Lan, zodat de bestanden weg kunnen (ook oude naam). Eerst dit: anders meldt
  ; T8-Lan dat het hulpdeel wegviel.
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /IM "T8-Lan.exe" /F'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /IM "t8-lan.exe" /F'
  Pop $0
  ; Draaide de DHCP-server of hotspot nog, dan staat de netwerkkaart nu nog op dat adres. Kan hij niet
  ; terug omdat hij los is, dan kan de gebruiker hem aansluiten en het opnieuw proberen. Kiest die voor
  ; Negeren, dan gaat ook de aantekening van die kaart weg: er is straks niets meer dat hem leest.
  ; Is dit een onderdeel van bijwerken, dan blijft de aantekening juist: de nieuwe versie gebruikt hem.
  ${Do}
    ${If} $UpdateMode = 1
      ${ExitDo}
    ${EndIf}
    nsExec::ExecToLog /TIMEOUT=300000 '"$INSTDIR\T8-Lan.exe" --restore-all'
    Pop $0
    ${If} $0 != 2
      ${ExitDo}
    ${EndIf}
    MessageBox MB_ABORTRETRYIGNORE|MB_ICONEXCLAMATION "$(t8CardNotRestored)" /SD IDIGNORE IDRETRY t8_opnieuw IDIGNORE t8_negeren
    Abort
    t8_negeren:
    ${ExitDo}
    t8_opnieuw:
  ${Loop}
  ${If} $UpdateMode = 1
    !insertmacro T8_HULPDEEL_WEG "--stop"
  ${Else}
    !insertmacro T8_HULPDEEL_WEG "--remove"
  ${EndIf}
  DetailPrint "T8-Lan: starten met Windows verwijderen..."
  nsExec::ExecToLog '"$SYSDIR\schtasks.exe" /End /TN "T8-Lan"'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\schtasks.exe" /Delete /TN "T8-Lan" /F'
  Pop $0
  ; Firewallregel opruimen.
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="T8-Lan"'
  Pop $0
  ${If} $UpdateMode <> 1
    ; De regel in de Run-sleutel, bij elke gebruiker die nu is aangemeld. Het register van een ander
    ; is dan dicht. Dat zelf openen doen we niet: blijft het daarna vastzitten, dan krijgt die gebruiker
    ; bij het aanmelden een leeg profiel. Zijn regel start niets meer, dus die kan geen kwaad.
    StrCpy $0 0
    ${Do}
      EnumRegKey $1 HKU "" $0
      ${If} $1 == ""
        ${ExitDo}
      ${EndIf}
      DeleteRegValue HKU "$1\Software\Microsoft\Windows\CurrentVersion\Run" "T8-Lan"
      DeleteRegValue HKU "$1\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "T8-Lan"
      IntOp $0 $0 + 1
    ${Loop}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; Het sjabloon laat deze plek staan als de instellingen blijven; T8-Lan gebruikt hem niet.
    DeleteRegKey HKLM "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKLM "${MANUKEY}"
    ; Een kaart die niet terug kon, waarvoor de gebruiker Negeren koos (src/recovery.rs).
    DeleteRegKey HKLM "SOFTWARE\T8-Lan-Recovery"
    ; Blijft alleen liggen als de stroom uitviel terwijl de DHCP-server draaide (src/recovery/owner.rs).
    Delete "$PROGRAMFILES64\T8-Lan-herstel.lock"
  ${EndIf}
!macroend
