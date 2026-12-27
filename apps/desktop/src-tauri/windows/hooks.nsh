; Windows remembers the icon of a program by its path. After an update it would go on showing the old
; one, so it is told to look again (SHCNE_ASSOCCHANGED, SHCNF_FLUSHNOWAIT).
!macro NSIS_HOOK_POSTINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0x3000, p 0, p 0)'
!macroend
