; Hooks NSIS de l'installeur rLine : règle de pare-feu pour le flux UDP entrant.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="rLine"'
  nsExec::ExecToLog 'netsh advfirewall firewall add rule name="rLine" dir=in action=allow protocol=UDP localport=47810 program="$INSTDIR\rLine.exe" profile=private,domain'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog 'netsh advfirewall firewall delete rule name="rLine"'
!macroend
