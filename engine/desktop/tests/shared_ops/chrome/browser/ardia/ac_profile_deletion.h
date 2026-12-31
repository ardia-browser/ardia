#pragma once
#include "base/files/file_path.h"
namespace ardia { inline bool g_deleting = false; inline bool IsProfileDeletionPending(const base::FilePath&) { return g_deleting; } }
