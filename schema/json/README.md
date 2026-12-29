The schemas in this directory are the JSON (meta-)schemas from:
    https://json-schema.org/

The naming is so that the `$schema` field from the local schemas is
encoded to generate a valid filename, and the schema is troed in that
file, as such (e.g. for the 2020-12 schema):
```
python -c '
import urllib, sys, requests
with open(urllib.parse.quote(sys.argv[1], safe=""), "wb") as f:
  f.write(requests.get(sys.argv[1]).content)' \
'https://json-schema.org/draft/2020-12/schema'
```
