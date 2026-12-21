@echo off
rem Unpack the three toolchain archives copied by push_toolchain.ps1. Run on the second build machine.
setlocal
if not defined LAPTOP_ROOT (echo set LAPTOP_ROOT & exit /b 1)
set ROOT=%LAPTOP_ROOT%\tools\rust
for %%N in (rustup cargo llvm-mingw) do (
  if exist "%ROOT%\%%N.tar" (
    if exist "%ROOT%\%%N" rmdir /s /q "%ROOT%\%%N"
    mkdir "%ROOT%\%%N"
    echo unpacking %%N
    tar -xf "%ROOT%\%%N.tar" -C "%ROOT%\%%N"
    if errorlevel 1 (echo FAILED %%N & exit /b 1)
    del "%ROOT%\%%N.tar"
  )
)
set RUSTUP_HOME=%ROOT%\rustup
set CARGO_HOME=%ROOT%\cargo
"%ROOT%\cargo\bin\cargo.exe" --version
"%ROOT%\cargo\bin\rustc.exe" --version
dir /b "%ROOT%"
