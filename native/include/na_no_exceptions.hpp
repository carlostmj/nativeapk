#pragma once

// MinGW x64 GCC cannot emit SEH for SysV-ABI wrappers that have C++ EH tables.
// The native guest bridge does not allow host C++ exceptions to cross ABI boundaries,
// so x64 GNU builds compile those translation units without exceptions and keep
// guarded blocks as their non-throwing path.
#if defined(NA_DISABLE_CPP_EXCEPTIONS) && !defined(__cpp_exceptions)
#define try if (true)
#define catch(...) else if (false)
#endif
