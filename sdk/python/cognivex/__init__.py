"""Deprecated alias of the ``persistora`` package (Persistora DB was called Cognivex DB).

``import cognivex`` keeps working for code written before the rebrand: it re-exports the
``persistora`` API under the old names and emits a ``DeprecationWarning``. Import
``persistora`` instead; this alias will be removed in a future release.
"""

import warnings

from persistora import MEMORY_TYPES, Persistora, PersistoraError, __version__

warnings.warn(
    "the 'cognivex' package is deprecated; import 'persistora' instead",
    DeprecationWarning,
    stacklevel=2,
)

Cognivex = Persistora
CognivexError = PersistoraError

__all__ = ["Cognivex", "CognivexError", "Persistora", "PersistoraError", "MEMORY_TYPES", "__version__"]
