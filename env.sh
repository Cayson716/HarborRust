VC="$(ls -d "/c/Program Files/Microsoft Visual Studio/18/Community/VC/Tools/MSVC/"* | tail -1)"; SDK="$HOME/.cargo/winsdk"
export PATH="$HOME/.cargo/bin:$VC/bin/Hostx64/x64:$PATH"
export LIB="$(cygpath -w "$VC/lib/x64");$(cygpath -w "$SDK/um/x64");$(cygpath -w "$SDK/ucrt/x64")"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER="$(cygpath -w "$VC/bin/Hostx64/x64/link.exe")"
