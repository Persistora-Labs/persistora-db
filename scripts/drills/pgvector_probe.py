"""Vector search probe for scripts/drills/pgvector-compat.sh (defect D4).

Creates a tenant and one memory (embedded by the server), then runs approximate vector
searches, which set `hnsw.iterative_scan`, and prints the HTTP status of each as JSON.
Synthetic data only.

Usage: python3 scripts/drills/pgvector_probe.py BASE_URL [SEARCHES]
"""

import json
import sys
import uuid

from cvx import HttpError, admin_token, call, ok


def main(base, searches):
    t = ok(base, "POST", "/v1/admin/tenants", admin=admin_token(),
           body={"name": f"pgvector-drill-{uuid.uuid4().hex[:8]}"})
    key = t["api_key"]
    ok(base, "POST", "/v1/memories", key,
       {"memory_type": "semantic", "content": "Synthetic customer prefers annual billing"})
    codes = []
    for _ in range(searches):
        try:
            status, _ = call(base, "POST", "/v1/memories/search", key,
                             {"query": "annual billing", "vector_strategy": "approximate"})
        except HttpError as e:
            status = e.status
        codes.append(status)
    print(json.dumps({"search_status": codes}))


if __name__ == "__main__":
    main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 3)
