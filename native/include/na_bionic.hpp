#pragma once

#include <cstdint>

namespace na::bionic {

enum class SymbolCategory {
    Memory,
    String,
    Io,
    AndroidLog,
    DynamicLinker,
    Threading,
    Math,
    CxxAbi,
    GraphicsStub,
    FallbackStub,
};

struct ResolvedSymbol {
    void* address;
    SymbolCategory category;
};

/** Resolve símbolo Bionic/Android pelo nome usando ponteiros com ABI System V AMD64. */
ResolvedSymbol resolve_symbol(const char* name) noexcept;

} // namespace na::bionic
