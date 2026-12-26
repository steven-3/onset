; Onset setup for Windows: a per-user install with no administrator prompt.
;
; Build it with scripts/build-windows-installer.sh, which passes:
;   VERSION      workspace version from Cargo.toml, such as 0.1.0
;   VI_VERSION   the same as four numbers, such as 0.1.0.0
;   BUNDLE_DIR   folder holding Onset.exe, inflect.exe and the two helpers
;   OUT_FILE     path of the setup program to write
;
; Command line:
;   /S           silent install or uninstall
; Each switch counts only as a whole argument, in any case: /LOG=C:/PURGE/x is not /PURGE.
; The install folder is always %LOCALAPPDATA%\Programs\Onset. /D= is ignored, and a copy of
; the uninstaller outside that folder does nothing.
;   /NOSTARTUP   install: do not start Onset at sign-in
;   /NOLAUNCH    install: do not start Onset when setup ends
;   /PURGE       uninstall: also remove settings, history and downloaded models
;
; Each run writes what it did to %TEMP%\Onset-Setup.log or %TEMP%\Onset-Uninstall.log, such as
; whether Onset quit when asked or had to be ended.
;
; The app contract this relies on (apps/windows/src): the running Onset owns a hidden window of
; class Onset.TrayHost that quits on WM_CLOSE within about 5 s, and holds the session mutex
; Local\Onset.SingleInstance until its process ends. Its data lives in %APPDATA%\Onset and
; %LOCALAPPDATA%\Onset (crates/inflect-core/src/paths.rs), never in the install folder.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
; The programs repeat each other's code, further apart than the usual 8 MB. More than 16 saves nothing.
SetCompressorDictSize 16
RequestExecutionLevel user

!ifndef VERSION & VI_VERSION & BUNDLE_DIR & OUT_FILE
  !error "Build with scripts/build-windows-installer.sh"
!endif

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinMessages.nsh
!include WinVer.nsh
!include x64.nsh

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Onset"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APP_WINDOW_CLASS "Onset.TrayHost"
!define APP_MUTEX "Local\Onset.SingleInstance"
!define SETUP_MUTEX "Local\Onset.Setup"
; How long Onset gets to quit after WM_CLOSE before setup ends it. The app allows itself 5 s.
!define QUIT_WAIT_TENTHS 100
!define MOVEFILE_REPLACE_WRITE_THROUGH 9
!define PROCESS_QUERY_TERMINATE_SYNC 0x101001

Name "Onset"
Caption "Onset Setup"
UninstallCaption "Onset Uninstall"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Onset"
BrandingText "Onset ${VERSION}"
ShowInstDetails hide
ShowUninstDetails hide

VIProductVersion "${VI_VERSION}"
VIFileVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "Onset"
VIAddVersionKey "CompanyName" "Onset"
VIAddVersionKey "FileDescription" "Onset Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Onset"

Var IsUpgrade
Var StartAtSignIn
Var LaunchAfter
Var Purge
Var PurgeBox
Var Failure
Var SwapOk
Var ClosedOnset
Var InstallLong
Var LogHandle
Var LogStart
Var LogNow

!define MUI_ICON "Onset.ico"
!define MUI_UNICON "Onset.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "Onset is not installed yet. Quit setup?"

!define MUI_WELCOMEPAGE_TITLE "Install Onset"
!define MUI_WELCOMEPAGE_TEXT "Onset turns what you say into text in any app. Speech to text runs on this PC.$\r$\n$\r$\nSetup installs Onset for your account only, so it does not need administrator rights. If Onset is running, setup closes it first."
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_HEADER_TEXT "Installing Onset"
!define MUI_PAGE_HEADER_SUBTEXT "This takes a few seconds."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Onset is installed"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT " "
!define MUI_INSTFILESPAGE_ABORTHEADER_TEXT "Setup stopped"
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "Onset was not installed or changed."
!insertmacro MUI_PAGE_INSTFILES
; MUI2 clears the other page settings after the page, but not these two.
!undef MUI_INSTFILESPAGE_ABORTHEADER_TEXT
!undef MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT
!define MUI_FINISHPAGE_TITLE "Onset is installed"
!define MUI_FINISHPAGE_TEXT "Onset is the icon near the clock. If you do not see it, click the small arrow there.$\r$\n$\r$\nThe first time, Onset asks before it downloads the speech model it needs."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Launch Onset"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchOnset
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Start Onset when I sign in"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION NoOp
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishLeave
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.ConfirmPage un.ConfirmLeave
!define MUI_PAGE_HEADER_TEXT "Removing Onset"
!define MUI_PAGE_HEADER_SUBTEXT "This takes a few seconds."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Onset is removed"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "You can close this window."
!define MUI_INSTFILESPAGE_ABORTHEADER_TEXT "Uninstall stopped"
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "Onset was not removed."
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------------------------------------
; The run log: one line per step, with the time since the run started.

!macro LOG text
  DetailPrint "${text}"
  ${If} $LogHandle != ""
    System::Call 'kernel32::GetTickCount() i .s'
    Pop $LogNow
    IntOp $LogNow $LogNow - $LogStart
    FileWriteUTF16LE $LogHandle "[$LogNow ms] ${text}$\r$\n"
  ${EndIf}
!macroend

!macro OPEN_LOG name
  System::Call 'kernel32::GetTickCount() i .s'
  Pop $LogStart
  ClearErrors
  FileOpen $LogHandle "$TEMP\${name}" w
  ${If} ${Errors}
    StrCpy $LogHandle ""
  ${Else}
    FileWriteUTF16LE /BOM $LogHandle ""
  ${EndIf}
!macroend

; ---------------------------------------------------------------------------------------------
; Closing a running Onset, shared by setup and the uninstaller.

; Out: $R7 is 1 when image path $R4 is one of the programs this pass ends. $9 picks the pass:
; "app" for Onset.exe, "helpers" for the two model helpers, "all" for the three.
!macro DEFINE_IS_OURS un
Function ${un}IsOurs
  StrCpy $R7 0
  ${If} $9 != "helpers"
  ${AndIf} $R4 == "$InstallLong\Onset.exe"
    StrCpy $R7 1
  ${EndIf}
  ${If} $9 != "app"
    ${If} $R4 == "$InstallLong\inflect-stt-worker.exe"
    ${OrIf} $R4 == "$InstallLong\inflect-llm-worker.exe"
      StrCpy $R7 1
    ${EndIf}
  ${EndIf}
FunctionEnd
!macroend

; Walks every process and compares its full image path with the installed programs, never a
; bare name, so copies in other folders are left alone. In: $9 the pass, $8 "end" to end the
; matches or "count" to count them. Out: $7 the number of matches still running.
!macro DEFINE_SWEEP un
Function ${un}Sweep
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R7
  Push $0
  Push $1
  StrCpy $7 0
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .R0'
  ${If} $R0 = -1
  ${OrIf} $R0 = 0
    Goto sweep_done
  ${EndIf}
  ; PROCESSENTRY32W is 556 bytes in a 32-bit process.
  System::Alloc 556
  Pop $R1
  System::Call '*$R1(i 556)'
  System::Call 'kernel32::Process32FirstW(p R0, p R1) i .r0'
  ${While} $0 <> 0
    System::Call '*$R1(i, i, i .R2)'
    System::Call 'kernel32::OpenProcess(i ${PROCESS_QUERY_TERMINATE_SYNC}, i 0, i R2) p .R3'
    ${If} $R3 <> 0
      System::Call 'kernel32::QueryFullProcessImageNameW(p R3, i 0, w .R4, *i ${NSIS_MAX_STRLEN}) i .r1'
      ${If} $1 <> 0
        Call ${un}IsOurs
        ${If} $R7 = 1
          ${If} $8 == "end"
            !insertmacro LOG "Ending $R4 (process $R2)"
            System::Call 'kernel32::TerminateProcess(p R3, i 1)'
            System::Call 'kernel32::WaitForSingleObject(p R3, i 5000) i .r1'
            ${If} $1 <> 0
              !insertmacro LOG "Could not end $R4 (process $R2)"
              IntOp $7 $7 + 1
            ${EndIf}
          ${Else}
            IntOp $7 $7 + 1
          ${EndIf}
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p R3)'
    ${EndIf}
    System::Call 'kernel32::Process32NextW(p R0, p R1) i .r0'
  ${EndWhile}
  System::Free $R1
  System::Call 'kernel32::CloseHandle(p R0)'
sweep_done:
  Pop $1
  Pop $0
  Pop $R7
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd
!macroend

; Asks Onset to quit, waits for it, then ends what is left of the installed copy.
; Out: $0 is 1 when no installed Onset.exe or helper runs any more. $ClosedOnset is 1 when Onset ran.
!macro DEFINE_STOP_ONSET un
Function ${un}StopOnset
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $InstallLong $INSTDIR
  System::Call 'kernel32::GetLongPathNameW(w "$INSTDIR", w .r1, i ${NSIS_MAX_STRLEN}) i .r2'
  ${If} $2 > 0
    StrCpy $InstallLong $1
  ${EndIf}

  ; Ask first. Only one Onset can run at a time, so the one holding the mutex is asked whatever
  ; folder it runs from: setup would otherwise launch a copy that hands over to it.
  StrCpy $3 0
  StrCpy $4 0
  ${Do}
    ${If} $3 = 0
      FindWindow $1 "${APP_WINDOW_CLASS}"
      ${If} $1 <> 0
        StrCpy $ClosedOnset 1
        !insertmacro LOG "Asking Onset to quit"
        System::Call 'kernel32::GetTickCount() i .r5'
        SendMessage $1 ${WM_CLOSE} 0 0 $2 /TIMEOUT=3000
        StrCpy $3 1
      ${EndIf}
    ${EndIf}
    System::Call 'kernel32::OpenMutexW(i 0x00100000, i 0, w "${APP_MUTEX}") p .r1 ?e'
    Pop $2
    ${If} $1 = 0
    ${AndIf} $2 = 2
      ${If} $3 = 1
        System::Call 'kernel32::GetTickCount() i .r2'
        IntOp $2 $2 - $5
        !insertmacro LOG "Onset quit by itself $2 ms after it was asked"
      ${ElseIf} $4 = 0
        !insertmacro LOG "Onset was not running"
      ${EndIf}
      ${Break}
    ${EndIf}
    ${If} $1 <> 0
      StrCpy $ClosedOnset 1
      System::Call 'kernel32::CloseHandle(p r1)'
    ${EndIf}
    IntOp $4 $4 + 1
    ${If} $4 >= ${QUIT_WAIT_TENTHS}
      !insertmacro LOG "Onset did not quit within 10 s"
      ${Break}
    ${EndIf}
    Sleep 100
  ${Loop}

  ; Then end what still runs from the install folder: the app first so it cannot start a helper
  ; again, then the helpers.
  StrCpy $8 "end"
  StrCpy $9 "app"
  Call ${un}Sweep
  StrCpy $9 "helpers"
  Call ${un}Sweep
  StrCpy $8 "count"
  StrCpy $9 "all"
  Call ${un}Sweep
  ${If} $7 = 0
    StrCpy $0 1
  ${Else}
    !insertmacro LOG "Installed Onset programs still running: $7"
    StrCpy $0 0
  ${EndIf}
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
FunctionEnd
!macroend

!macro DEFINE_SETUP_MUTEX un
Function ${un}TakeSetupMutex
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "${SETUP_MUTEX}") p .r0 ?e'
  Pop $1
  ${If} $1 = 183
    MessageBox MB_ICONINFORMATION|MB_OK "Onset Setup is already running." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd
!macroend

; Out: $0 is 1 when one whole argument of the command line is the switch on the stack, in any
; case. An argument that only contains it, such as /LOG=C:/PURGE/notes or /PURGEX, is not it.
!macro DEFINE_HAS_SWITCH un
Function ${un}HasSwitch
  Exch $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  StrCpy $0 0
  StrCpy $R5 $CMDLINE
  System::Call 'shell32::CommandLineToArgvW(w R5, *i .R1) p .R2'
  ${If} $R2 <> 0
    ; The first argument is the program itself.
    StrCpy $R3 1
    ${While} $R3 < $R1
      IntOp $R4 $R3 * ${NSIS_PTR_SIZE}
      IntPtrOp $R4 $R2 + $R4
      System::Call '*$R4(p .R4)'
      System::Call 'kernel32::lstrcpynW(w .R5, p R4, i ${NSIS_MAX_STRLEN})'
      ; Compared character by character, ignoring only case. The usual comparison follows
      ; language rules and skips characters such as a soft hyphen.
      System::Call 'kernel32::CompareStringOrdinal(w R5, i -1, w R0, i -1, i 1) i .R4'
      ${If} $R4 = 2
        StrCpy $0 1
      ${EndIf}
      IntOp $R3 $R3 + 1
    ${EndWhile}
    System::Call 'kernel32::LocalFree(p R2)'
  ${EndIf}
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd
!macroend

; In: $0 a base folder such as $APPDATA. Out: $1 is 1 only when it is an absolute path, on a
; drive or a network share, to a folder that exists and is not a drive or share root. An empty or
; odd value never becomes the base of an install or of a recursive delete.
!macro DEFINE_IS_SAFE_BASE un
Function ${un}IsSafeBase
  StrCpy $1 0
  StrLen $2 $0
  ${If} $2 < 3
    Return
  ${EndIf}
  StrCpy $2 $0 2 1
  StrCpy $3 $0 2
  ${If} $2 != ":\"
  ${AndIf} $3 != "\\"
    Return
  ${EndIf}
  System::Call 'shlwapi::PathIsRootW(w r0) i .r2'
  ${If} $2 <> 0
    Return
  ${EndIf}
  ${IfNot} ${FileExists} "$0\*.*"
    Return
  ${EndIf}
  StrCpy $1 1
FunctionEnd
!macroend

!insertmacro DEFINE_IS_OURS ""
!insertmacro DEFINE_IS_OURS "un."
!insertmacro DEFINE_SWEEP ""
!insertmacro DEFINE_SWEEP "un."
!insertmacro DEFINE_STOP_ONSET ""
!insertmacro DEFINE_STOP_ONSET "un."
!insertmacro DEFINE_SETUP_MUTEX ""
!insertmacro DEFINE_SETUP_MUTEX "un."
!insertmacro DEFINE_HAS_SWITCH ""
!insertmacro DEFINE_HAS_SWITCH "un."
!insertmacro DEFINE_IS_SAFE_BASE ""
!insertmacro DEFINE_IS_SAFE_BASE "un."

; ---------------------------------------------------------------------------------------------
; Setup

Function .onInit
  Call TakeSetupMutex
  !insertmacro OPEN_LOG "Onset-Setup.log"
  !insertmacro LOG "Onset Setup ${VERSION}: $CMDLINE"
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP|MB_OK "Onset needs 64-bit Windows." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${IfNot} ${AtLeastBuild} 10240
    MessageBox MB_ICONSTOP|MB_OK "Onset needs Windows 10 or later." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}

  ; The install folder is fixed, so setup never works in a folder that holds other files.
  StrCpy $0 $LOCALAPPDATA
  Call IsSafeBase
  ${If} $1 <> 1
    !insertmacro LOG "Failed: LOCALAPPDATA is not a usable path ($LOCALAPPDATA)"
    MessageBox MB_ICONSTOP|MB_OK "Setup cannot find your local app data folder, so it cannot install Onset." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${If} $INSTDIR != "$LOCALAPPDATA\Programs\Onset"
    !insertmacro LOG "Ignoring the install folder $INSTDIR from the command line"
  ${EndIf}
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Onset"

  ${If} ${FileExists} "$INSTDIR\Onset.exe"
    StrCpy $IsUpgrade 1
  ${Else}
    StrCpy $IsUpgrade 0
  ${EndIf}

  ; A new install starts at sign-in. An upgrade keeps what the person chose before.
  StrCpy $StartAtSignIn 1
  ${If} $IsUpgrade = 1
    ClearErrors
    ReadRegStr $R1 HKCU "${RUN_KEY}" "Onset"
    ${If} ${Errors}
      StrCpy $StartAtSignIn 0
    ${EndIf}
  ${EndIf}
  Push "/NOSTARTUP"
  Call HasSwitch
  ${If} $0 = 1
    StrCpy $StartAtSignIn 0
  ${EndIf}
  Push "/NOLAUNCH"
  Call HasSwitch
  ${If} $0 = 1
    StrCpy $LaunchAfter 0
  ${Else}
    StrCpy $LaunchAfter 1
  ${EndIf}
  !insertmacro LOG "Install folder $INSTDIR, upgrade $IsUpgrade, start at sign-in $StartAtSignIn, launch $LaunchAfter"
FunctionEnd

; Runs `macro name` for each installed file.
!macro FOR_EACH_FILE macro
  !insertmacro ${macro} "Onset.exe"
  !insertmacro ${macro} "inflect.exe"
  !insertmacro ${macro} "inflect-stt-worker.exe"
  !insertmacro ${macro} "inflect-llm-worker.exe"
  !insertmacro ${macro} "Onset.ico"
  !insertmacro ${macro} "Uninstall.exe"
!macroend

!macro DELETE_STAGED name
  Delete "$INSTDIR\${name}.new"
!macroend

!macro DELETE_OLD name
  Delete "$INSTDIR\${name}.old"
!macroend

; Moves $1 to $2. Antivirus can hold a file it has not seen before for a moment, so this tries
; for 2 s. Out: $0 is 0 when it did not work.
Function MoveIntoPlace
  StrCpy $3 0
  ${Do}
    System::Call 'kernel32::MoveFileExW(w r1, w r2, i ${MOVEFILE_REPLACE_WRITE_THROUGH}) i .r0'
    IntOp $3 $3 + 1
    ${If} $0 <> 0
    ${OrIf} $3 > 10
      ${Break}
    ${EndIf}
    Sleep 200
  ${Loop}
  ${If} $0 = 0
    !insertmacro LOG "Could not move $1"
  ${ElseIf} $3 > 1
    !insertmacro LOG "Moved $1 at try $3"
  ${EndIf}
FunctionEnd

!macro MOVE from to
  StrCpy $1 "$INSTDIR\${from}"
  StrCpy $2 "$INSTDIR\${to}"
  Call MoveIntoPlace
!macroend

; Phase 1: move each current file aside.
!macro MOVE_ASIDE name
  ${If} $SwapOk = 1
  ${AndIf} ${FileExists} "$INSTDIR\${name}"
    !insertmacro MOVE "${name}" "${name}.old"
    ${If} $0 = 0
      StrCpy $SwapOk 0
    ${EndIf}
  ${EndIf}
!macroend

; Phase 2: move each staged file into place.
!macro MOVE_IN name
  ${If} $SwapOk = 1
    !insertmacro MOVE "${name}.new" "${name}"
    ${If} $0 = 0
      StrCpy $SwapOk 0
    ${EndIf}
  ${EndIf}
!macroend

; Undo: put back each file moved aside, and remove each new file that had no old one.
!macro ROLL_BACK name
  ${If} ${FileExists} "$INSTDIR\${name}.old"
    !insertmacro MOVE "${name}.old" "${name}"
  ${ElseIfNot} ${FileExists} "$INSTDIR\${name}.new"
    Delete "$INSTDIR\${name}"
  ${EndIf}
  Delete "$INSTDIR\${name}.new"
!macroend

Section "Onset" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; Leftovers of an earlier setup that stopped half way.
  !insertmacro FOR_EACH_FILE DELETE_STAGED
  !insertmacro FOR_EACH_FILE DELETE_OLD

  ; Unpack next to the current files first, so the running app is closed only once everything
  ; it needs is on disk.
  !insertmacro LOG "Unpacking Onset ${VERSION}"
  SetDetailsPrint listonly
  ClearErrors
  File "/oname=Onset.exe.new" "${BUNDLE_DIR}/Onset.exe"
  File "/oname=inflect.exe.new" "${BUNDLE_DIR}/inflect.exe"
  File "/oname=inflect-stt-worker.exe.new" "${BUNDLE_DIR}/inflect-stt-worker.exe"
  File "/oname=inflect-llm-worker.exe.new" "${BUNDLE_DIR}/inflect-llm-worker.exe"
  File "/oname=Onset.ico.new" "Onset.ico"
  WriteUninstaller "$INSTDIR\Uninstall.exe.new"
  SetDetailsPrint both
  ${If} ${Errors}
    !insertmacro FOR_EACH_FILE DELETE_STAGED
    StrCpy $Failure "Setup could not write to $INSTDIR. Check that the disk has space and try again."
    Goto failed
  ${EndIf}

  StrCpy $ClosedOnset 0
  Call StopOnset
  ${If} $0 <> 1
    !insertmacro FOR_EACH_FILE DELETE_STAGED
    StrCpy $Failure "Onset is still running and could not be closed. Quit Onset, then run setup again."
    Goto failed
  ${EndIf}

  !insertmacro LOG "Replacing the files"
  StrCpy $SwapOk 1
  !insertmacro FOR_EACH_FILE MOVE_ASIDE
  !insertmacro FOR_EACH_FILE MOVE_IN
  ${If} $SwapOk <> 1
    !insertmacro FOR_EACH_FILE ROLL_BACK
    StrCpy $Failure "Setup could not replace the files in $INSTDIR. Nothing was changed. Close any program using them and try again."
    Goto failed
  ${EndIf}
  !insertmacro FOR_EACH_FILE DELETE_OLD
  !insertmacro LOG "Files in place"

  CreateShortCut "$SMPROGRAMS\Onset.lnk" "$INSTDIR\Onset.exe" "" "$INSTDIR\Onset.ico" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Onset"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Onset"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\Onset.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0
  !insertmacro LOG "Shortcut and Apps entry written"
  Return

failed:
  !insertmacro LOG "Failed: $Failure"
  MessageBox MB_ICONSTOP|MB_OK "$Failure" /SD IDOK
  ; Setup changed nothing, so the Onset it closed starts again.
  ${If} $ClosedOnset = 1
  ${AndIf} $LaunchAfter = 1
  ${AndIf} ${FileExists} "$INSTDIR\Onset.exe"
    Call LaunchOnset
  ${EndIf}
  SetErrorLevel 2
  Abort "$Failure"
SectionEnd

Function ApplyStartAtSignIn
  ${If} $StartAtSignIn = 1
    WriteRegStr HKCU "${RUN_KEY}" "Onset" '"$INSTDIR\Onset.exe"'
    !insertmacro LOG "Start at sign-in on"
  ${Else}
    DeleteRegValue HKCU "${RUN_KEY}" "Onset"
    !insertmacro LOG "Start at sign-in off"
  ${EndIf}
FunctionEnd

Function LaunchOnset
  SetOutPath "$INSTDIR"
  Exec '"$INSTDIR\Onset.exe"'
  !insertmacro LOG "Launched Onset"
FunctionEnd

Function NoOp
FunctionEnd

Function FinishShow
  ${If} $StartAtSignIn = 1
    SendMessage $mui.FinishPage.ShowReadme ${BM_SETCHECK} ${BST_CHECKED} 0
  ${Else}
    SendMessage $mui.FinishPage.ShowReadme ${BM_SETCHECK} ${BST_UNCHECKED} 0
  ${EndIf}
  ${If} $LaunchAfter = 1
    SendMessage $mui.FinishPage.Run ${BM_SETCHECK} ${BST_CHECKED} 0
  ${Else}
    SendMessage $mui.FinishPage.Run ${BM_SETCHECK} ${BST_UNCHECKED} 0
  ${EndIf}
FunctionEnd

; Runs before MUI acts on "Launch Onset", so the Run value is in place before the app starts.
Function FinishLeave
  SendMessage $mui.FinishPage.ShowReadme ${BM_GETCHECK} 0 0 $0
  ${If} $0 = ${BST_CHECKED}
    StrCpy $StartAtSignIn 1
  ${Else}
    StrCpy $StartAtSignIn 0
  ${EndIf}
  Call ApplyStartAtSignIn
FunctionEnd

; The finish page does this when setup shows its pages.
Function .onInstSuccess
  ${If} ${Silent}
    Call ApplyStartAtSignIn
    ${If} $LaunchAfter = 1
      Call LaunchOnset
    ${EndIf}
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------------------------
; Uninstaller

Function un.onInit
  Call un.TakeSetupMutex
  !insertmacro OPEN_LOG "Onset-Uninstall.log"
  !insertmacro LOG "Onset Uninstall ${VERSION}: $CMDLINE"
  ; Act only on the one install folder, whatever folder this copy was started from.
  StrCpy $0 $LOCALAPPDATA
  Call un.IsSafeBase
  StrCpy $R2 $1
  StrCpy $0 "$LOCALAPPDATA\Programs\Onset"
  Call un.LongPath
  StrCpy $R1 $1
  StrCpy $0 $INSTDIR
  Call un.LongPath
  ${If} $R2 <> 1
  ${OrIf} $1 != $R1
    !insertmacro LOG "Refused: this uninstaller is in $INSTDIR, not in $LOCALAPPDATA\Programs\Onset"
    MessageBox MB_ICONSTOP|MB_OK "This uninstaller is not in the Onset install folder, so it changes nothing." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ; From here on every path is built from the fixed folder, not from the spelling this copy
  ; was started with.
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Onset"
  Push "/PURGE"
  Call un.HasSwitch
  StrCpy $Purge $0
FunctionEnd

; In: $0 a path. Out: $1 the same path with short names expanded, or $0 when that fails.
Function un.LongPath
  System::Call 'kernel32::GetLongPathNameW(w r0, w .r1, i ${NSIS_MAX_STRLEN}) i .r2'
  ${If} $2 = 0
  ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
    StrCpy $1 $0
  ${EndIf}
FunctionEnd

Function un.ConfirmPage
  !insertmacro MUI_HEADER_TEXT "Uninstall Onset" "Remove Onset from this PC."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 48u "Onset will be removed from this PC. If Onset is running, it closes first.$\r$\n$\r$\nYour settings, history and downloaded models stay unless you choose to remove them."
  Pop $0
  ${NSD_CreateCheckbox} 0 60u 100% 12u "Also remove my settings, history and downloaded models"
  Pop $PurgeBox
  ${If} $Purge = 1
    ${NSD_Check} $PurgeBox
  ${EndIf}
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Uninstall"
  nsDialogs::Show
FunctionEnd

Function un.ConfirmLeave
  ${NSD_GetState} $PurgeBox $0
  ${If} $0 = ${BST_CHECKED}
    StrCpy $Purge 1
  ${Else}
    StrCpy $Purge 0
  ${EndIf}
FunctionEnd


!macro UNINSTALL_FILE name
  Delete "$INSTDIR\${name}"
  Delete "$INSTDIR\${name}.new"
  Delete "$INSTDIR\${name}.old"
!macroend

Section "Uninstall"
  !insertmacro LOG "Install folder $INSTDIR, remove data $Purge"
  Call un.StopOnset
  ${If} $0 <> 1
    !insertmacro LOG "Failed: Onset is still running"
    MessageBox MB_ICONSTOP|MB_OK "Onset is still running and could not be closed. Quit Onset, then try again." /SD IDOK
    SetErrorLevel 2
    Abort "Onset is still running."
  ${EndIf}

  ; Named files only, and the folder only once it is empty: the install folder may have been
  ; chosen with /D, and nothing else in it is ours to delete.
  !insertmacro FOR_EACH_FILE UNINSTALL_FILE
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Onset.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "Onset"
  DeleteRegKey HKCU "${UNINST_KEY}"
  !insertmacro LOG "Programs, shortcut, Run value and Apps entry removed"

  ${If} $Purge = 1
    StrCpy $0 $APPDATA
    Call un.IsSafeBase
    ${If} $1 = 1
      !insertmacro LOG "Removing $APPDATA\Onset"
      RMDir /r "$APPDATA\Onset"
    ${Else}
      !insertmacro LOG "Kept the roaming data folder: APPDATA is not a usable path ($APPDATA)"
    ${EndIf}
    StrCpy $0 $LOCALAPPDATA
    Call un.IsSafeBase
    ${If} $1 = 1
      !insertmacro LOG "Removing $LOCALAPPDATA\Onset"
      RMDir /r "$LOCALAPPDATA\Onset"
    ${Else}
      !insertmacro LOG "Kept the local data folder: LOCALAPPDATA is not a usable path ($LOCALAPPDATA)"
    ${EndIf}
  ${EndIf}
SectionEnd
