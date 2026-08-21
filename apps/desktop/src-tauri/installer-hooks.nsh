!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.torrent" "" "BitTorrent metadata file"
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.torrent\DefaultIcon" "" '"$INSTDIR\BitQuarry.exe",0'
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.torrent\shell\open" "" "Open with BitQuarry"
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.torrent\shell\open\command" "" '"$INSTDIR\BitQuarry.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.torrent\OpenWithProgids" "Jivaro.BitQuarry.torrent" ""

  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.magnet" "" "URL:magnet protocol"
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.magnet" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.magnet\DefaultIcon" "" '"$INSTDIR\BitQuarry.exe",0'
  WriteRegStr HKCU "Software\Classes\Jivaro.BitQuarry.magnet\shell\open\command" "" '"$INSTDIR\BitQuarry.exe" "%1"'

  WriteRegStr HKCU "Software\Classes\Applications\BitQuarry.exe" "FriendlyAppName" "BitQuarry"
  WriteRegStr HKCU "Software\Classes\Applications\BitQuarry.exe\DefaultIcon" "" '"$INSTDIR\BitQuarry.exe",0'
  WriteRegStr HKCU "Software\Classes\Applications\BitQuarry.exe\shell\open\command" "" '"$INSTDIR\BitQuarry.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\Applications\BitQuarry.exe\SupportedTypes" ".torrent" ""

  WriteRegStr HKCU "Software\Jivaro\BitQuarry\Capabilities" "ApplicationName" "BitQuarry"
  WriteRegStr HKCU "Software\Jivaro\BitQuarry\Capabilities" "ApplicationDescription" "A lightweight BitTorrent client for Windows."
  WriteRegStr HKCU "Software\Jivaro\BitQuarry\Capabilities" "ApplicationIcon" '"$INSTDIR\BitQuarry.exe",0'
  WriteRegStr HKCU "Software\Jivaro\BitQuarry\Capabilities\FileAssociations" ".torrent" "Jivaro.BitQuarry.torrent"
  WriteRegStr HKCU "Software\Jivaro\BitQuarry\Capabilities\URLAssociations" "magnet" "Jivaro.BitQuarry.magnet"
  WriteRegStr HKCU "Software\RegisteredApplications" "BitQuarry" "Software\Jivaro\BitQuarry\Capabilities"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "Software\RegisteredApplications" "BitQuarry"
  DeleteRegKey HKCU "Software\Jivaro\BitQuarry\Capabilities"
  DeleteRegKey /ifempty HKCU "Software\Jivaro\BitQuarry"
  DeleteRegKey /ifempty HKCU "Software\Jivaro"
  DeleteRegValue HKCU "Software\Classes\.torrent\OpenWithProgids" "Jivaro.BitQuarry.torrent"
  DeleteRegKey /ifempty HKCU "Software\Classes\.torrent\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.torrent"
  DeleteRegKey HKCU "Software\Classes\Jivaro.BitQuarry.torrent"
  DeleteRegKey HKCU "Software\Classes\Jivaro.BitQuarry.magnet"
  DeleteRegKey HKCU "Software\Classes\Applications\BitQuarry.exe"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
