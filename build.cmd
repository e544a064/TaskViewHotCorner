@echo off
rem Portable local build helper.
rem
rem Plain `cargo build --release` works once a MinGW-w64 toolchain is on PATH.
rem A terminal opened before WinLibs was installed does not see it yet; this
rem script locates the toolchain and puts it on PATH for the Cargo invocation.
rem
rem Examples:
rem   build.cmd                      (release build)
rem   build.cmd test
rem   build.cmd build --release
setlocal EnableExtensions

set "MINGW="
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.*") do (
    if exist "%%D\mingw64\bin\gcc.exe" set "MINGW=%%D\mingw64\bin"
)
if not defined MINGW for %%P in (gcc.exe) do set "MINGW=%%~dpP"
if not defined MINGW if exist "C:\msys64\mingw64\bin\gcc.exe" set "MINGW=C:\msys64\mingw64\bin"
if not defined MINGW if exist "C:\mingw64\bin\gcc.exe" set "MINGW=C:\mingw64\bin"

if not defined MINGW (
    echo [build] Could not find a MinGW-w64 toolchain. 1>&2
    echo [build] Install WinLibs with: 1>&2
    echo [build]   winget install BrechtSanders.WinLibs.POSIX.MSVCRT 1>&2
    exit /b 1
)

set "PATH=%MINGW%;%PATH%"

if "%~1"=="" goto release
cargo %*
exit /b %ERRORLEVEL%

:release
cargo build --release
exit /b %ERRORLEVEL%
