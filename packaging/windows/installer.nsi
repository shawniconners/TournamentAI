; Single per-user installer. Never kills work or recursively deletes owner files.
Unicode true
RequestExecutionLevel user
SetCompressor /SOLID zlib
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "nsDialogs.nsh"
Name "TournamentAI"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\TournamentAI"
BrandingText "TournamentAI — local scientific instrument"
VIProductVersion "${WINDOWS_VERSION}"
VIAddVersionKey "ProductName" "TournamentAI"
VIAddVersionKey "FileDescription" "TournamentAI per-user Windows installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Shawn Conners"
!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\tournament-ai.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open TournamentAI Control Panel"
!insertmacro MUI_PAGE_WELCOME
!define MUI_LICENSEPAGE_CHECKBOX
!define MUI_LICENSEPAGE_CHECKBOX_TEXT "I accept the Microsoft component terms"
!define MUI_LICENSEPAGE_TEXT_TOP "Review the Microsoft runtime terms and SmartScreen/privacy notices below. TournamentAI original code remains MIT licensed."
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE MicrosoftTermsLeave
!insertmacro MUI_PAGE_LICENSE "${MICROSOFT_TERMS}"
Page custom OptionsCreate OptionsLeave
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Var TestID
Var TestWorkspace
Var Registration
Var Shortcut
Var Startup
Var StartupOption
Var Dialog
Var Checkbox
Var Parameters
Var ScopeNamespace
Var MicrosoftTermsAccepted
Var MicrosoftTermsMethod

Function Scope
  StrCpy $Registration "TournamentAI"
  StrCpy $Shortcut "TournamentAI"
  StrCpy $ScopeNamespace "desktop-synthetic-v1"
  ${If} $TestID != ""
    StrCpy $0 $TestID 13
    ${If} $0 != "desktop-test-"
      SetErrorLevel 2
      Abort "Invalid isolated test identifier."
    ${EndIf}
    StrCpy $Registration "TournamentAI-$TestID"
    StrCpy $Shortcut "TournamentAI test - $TestID"
    StrCpy $ScopeNamespace "$TestID"
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\TournamentAI"
      SetErrorLevel 2
      Abort "An isolated installation directory is required for test mode."
    ${EndIf}
  ${EndIf}
FunctionEnd

Function MicrosoftTermsLeave
  StrCpy $MicrosoftTermsAccepted 1
  StrCpy $MicrosoftTermsMethod "interactive"
FunctionEnd

Function .onInit
  StrCpy $MicrosoftTermsAccepted 0
  StrCpy $MicrosoftTermsMethod ""
  SetShellVarContext current
  SetRegView 64
  ${IfNot} ${IsNativeAMD64}
    MessageBox MB_OK|MB_ICONSTOP "TournamentAI requires Windows x64."
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "TournamentAI requires Windows 10 or Windows 11."
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${GetParameters} $Parameters
  IfSilent 0 microsoft_terms_ready
    ${GetOptions} $Parameters "/ACCEPTMICROSOFT=" $MicrosoftTermsAccepted
    ${If} $MicrosoftTermsAccepted != "1"
      SetErrorLevel 10
      Quit
    ${EndIf}
    StrCpy $MicrosoftTermsMethod "silent-assertion"
  microsoft_terms_ready:
  ${GetOptions} $Parameters "/TESTID=" $TestID
  ${GetOptions} $Parameters "/TESTWORKSPACE=" $TestWorkspace
  Call Scope
  ; Installation and sign-in are independent of scientific owner settings.
  StrCpy $Startup 0
  StrCpy $StartupOption ""
  ${GetOptions} $Parameters "/AUTOSTART=" $StartupOption
  ${If} $StartupOption == "1"
    StrCpy $Startup 1
  ${ElseIf} $StartupOption == ""
    ClearErrors
    ReadRegDWORD $Startup HKCU "Software\TournamentAI\Desktop\$ScopeNamespace" "StartAtSignIn"
    ${If} ${Errors}
      StrCpy $Startup 0
      ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "$Registration"
      ${If} $0 != ""
        StrCpy $Startup 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function OptionsCreate
  nsDialogs::Create 1018
  Pop $Dialog
  ${NSD_CreateLabel} 0 0 100% 38u "TournamentAI runs locally. No TournamentAI account, subscription or API key is required. This developer preview starts with a new research workspace. Earlier research remains untouched."
  Pop $0
  ${NSD_CreateCheckbox} 0 50u 100% 24u "Start TournamentAI automatically when I sign in to Windows."
  Pop $Checkbox
  ${NSD_SetState} $Checkbox $Startup
  ${NSD_CreateLabel} 0 85u 100% 35u "Sign-in startup makes the runtime and tray available without opening the Control Panel. You can change this later in the Control Panel."
  Pop $0
  nsDialogs::Show
FunctionEnd
Function OptionsLeave
  ${NSD_GetState} $Checkbox $Startup
FunctionEnd

!macro Preflight ID
  IfFileExists "$INSTDIR\tournament-ai.exe" 0 preflight_done_${ID}
  IfFileExists "$INSTDIR\installation-manifest.json" +4 0
    MessageBox MB_OK|MB_ICONSTOP "This folder contains another TournamentAI layout. Preserve it and choose a separate installation; no files were replaced." /SD IDOK
    SetErrorLevel 3
    Abort
  ExecWait '$\"$INSTDIR\tournament-ai.exe$\" --prepare-update' $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "TournamentAI could not be stopped safely. Finish or explicitly cancel accepted work, close the Control Panel and disconnect AI clients, then run this installer again. Research and settings have not been removed." /SD IDOK
    SetErrorLevel 42
    Abort
  ${EndIf}
  preflight_done_${ID}:
!macroend

Function WebViewAvailable
  StrCpy $0 ""
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == "0.0.0.0"
    StrCpy $0 ""
  ${EndIf}
FunctionEnd

Section "TournamentAI" Main
  ${If} $MicrosoftTermsAccepted != "1"
    SetErrorLevel 10
    Abort "Microsoft component terms have not been accepted."
  ${EndIf}
  !insertmacro Preflight install
  !include "${CHECK_LIST}"
  ; File overwrite errors abort; do not offer ignore/reboot/forced process kill.
  SetOverwrite on
  SetOutPath "$INSTDIR"
  ClearErrors
  File /r "${PAYLOAD}\*.*"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "Installed files are in use or unavailable. Disconnect AI clients and close TournamentAI, then rerun the installer to repair it. Research and settings are preserved." /SD IDOK
    SetErrorLevel 4
    Abort
  ${EndIf}
  ${If} $TestID != ""
    ExecWait '$\"$INSTDIR\tournament-ai.exe$\" --configure-test $\"$TestID$\" $\"$TestWorkspace$\"' $0
    ${If} $0 != 0
      SetErrorLevel 5
      Abort "Invalid isolated test workspace."
    ${EndIf}
  ${EndIf}
  Call WebViewAvailable
  ${If} $0 == ""
    InitPluginsDir
    File /oname=$PLUGINSDIR\MicrosoftEdgeWebView2RuntimeInstallerX64.exe "${WEBVIEW}"
    ExecWait '$\"$PLUGINSDIR\MicrosoftEdgeWebView2RuntimeInstallerX64.exe$\" /silent /install' $1
    Call WebViewAvailable
    ${If} $0 == ""
      MessageBox MB_OK|MB_ICONSTOP "Microsoft WebView2 could not be installed. Repair that prerequisite, then rerun TournamentAI setup. Research and settings are preserved." /SD IDOK
      SetErrorLevel 6
      Abort
    ${EndIf}
  ${EndIf}
  ${If} $Startup == 1
    ExecWait '$\"$INSTDIR\tournament-ai.exe$\" --set-startup true' $0
  ${Else}
    ExecWait '$\"$INSTDIR\tournament-ai.exe$\" --set-startup false' $0
  ${EndIf}
  ${If} $0 != 0
    SetErrorLevel 7
    Abort "Could not save the sign-in startup preference."
  ${EndIf}
  WriteINIStr "$INSTDIR\microsoft-terms-acceptance.ini" "MicrosoftTerms" "SHA256" "${MICROSOFT_TERMS_SHA256}"
  WriteINIStr "$INSTDIR\microsoft-terms-acceptance.ini" "MicrosoftTerms" "Method" "$MicrosoftTermsMethod"
  WriteINIStr "$INSTDIR\uninstall-context.ini" "Installation" "TestID" "$TestID"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\$Shortcut.lnk" "$INSTDIR\tournament-ai.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "DisplayName" "$Shortcut"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration" "NoRepair" 1
SectionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  ReadINIStr $TestID "$INSTDIR\uninstall-context.ini" "Installation" "TestID"
  StrCpy $Registration "TournamentAI"
  StrCpy $Shortcut "TournamentAI"
  ${If} $TestID != ""
    StrCpy $Registration "TournamentAI-$TestID"
    StrCpy $Shortcut "TournamentAI test - $TestID"
  ${EndIf}
FunctionEnd
Section "Uninstall"
  !insertmacro Preflight uninstall
  !include "${CHECK_LIST}"
  ExecWait '$\"$INSTDIR\tournament-ai.exe$\" --remove-startup-if-owned' $0
  ${If} $0 != 0
    SetErrorLevel 7
    Abort "Cannot remove this installation's sign-in startup entry."
  ${EndIf}
  Delete "$SMPROGRAMS\$Shortcut.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$Registration"
  ; Generated exact file list: never recursively remove the installation/data root.
  !include "${DELETE_LIST}"
  Delete "$INSTDIR\installation-test.json"
  Delete "$INSTDIR\uninstall-context.ini"
  Delete "$INSTDIR\microsoft-terms-acceptance.ini"
  Delete "$INSTDIR\Uninstall.exe"
  !include "${DIRECTORY_LIST}"
  RMDir "$INSTDIR\preparation"
  RMDir "$INSTDIR"
SectionEnd
