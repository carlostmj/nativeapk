#pragma once

// Dynarmic's bundled MCL forwards Boost.Variant through a developer-specific
// absolute path. Overlay the real public Boost headers so clean builds do not
// depend on that machine-local path.
#include <boost/variant/variant.hpp>
#include <boost/variant/recursive_variant.hpp>
#include <boost/variant/recursive_wrapper.hpp>
#include <boost/variant/get.hpp>
#include <boost/variant/apply_visitor.hpp>
#include <boost/variant/static_visitor.hpp>
#include <boost/variant/visitor_ptr.hpp>
