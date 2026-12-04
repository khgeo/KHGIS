# KHGIS GEE bridge

KHGIS's **GEE LULC** panel (Raster › GEE LULC Toolkit) runs YAM Sarath's GEE LULC Toolkit on
Google Earth Engine through this small service: KHGIS sends the study area and the choices made in
the panel, the service builds the Earth Engine objects with the toolkit's own code
(`gee_lulc_toolkit/gee_utils.py` and `auto_lulc.py`, unchanged from the plugin's 1.4.4) and
answers with the tables, points and GeoTIFFs, which KHGIS adds as layers.

The service holds no data between requests, and Earth Engine runs under its credentials, so
students using KHGIS online need no Earth Engine account of their own.

## On this computer

```sh
pip install -r packaging/gee-bridge/requirements.txt
earthengine authenticate                     # once
python packaging/gee-bridge/khgis_gee_bridge.py --project gee-geotech
```

In KHGIS, the GEE LULC panel's **Setup** tab: bridge address `http://localhost:8765`, **Connect**.

## Cloud Run (for the web app and every student)

```sh
# once: a registry and the service account
gcloud artifacts repositories create khgis --repository-format docker --location asia-southeast1 --project gee-geotech
gcloud iam service-accounts create khgis-gee --project gee-geotech
gcloud projects add-iam-policy-binding gee-geotech \
  --member serviceAccount:khgis-gee@gee-geotech.iam.gserviceaccount.com --role roles/earthengine.writer
gcloud projects add-iam-policy-binding gee-geotech \
  --member serviceAccount:khgis-gee@gee-geotech.iam.gserviceaccount.com --role roles/serviceusage.serviceUsageConsumer

# from the repository root, each time the bridge changes
gcloud builds submit --project gee-geotech --config packaging/gee-bridge/cloudbuild.yaml .
gcloud run deploy khgis-gee-bridge --image asia-southeast1-docker.pkg.dev/gee-geotech/khgis/gee-bridge \
  --project gee-geotech --region asia-southeast1 --memory 1Gi --cpu 1 --timeout 900 --allow-unauthenticated \
  --service-account khgis-gee@gee-geotech.iam.gserviceaccount.com \
  --set-env-vars EE_PROJECT=gee-geotech,KHGIS_BRIDGE_ORIGINS=https://khgeo.github.io
```

The service account needs the **Earth Engine Resource Writer** (or Viewer) role on the project and
the project must be registered for Earth Engine. Enter the service's URL in the panel's
**Setup** tab.

## Settings (environment)

| Variable | Default | Meaning |
|---|---|---|
| `PORT` | `8765` (`8080` on Cloud Run) | Port to listen on. |
| `EE_PROJECT` | — | Google Cloud project for Earth Engine (`--project`). |
| `KHGIS_BRIDGE_ORIGINS` | `*` | Web origins allowed to call it, comma-separated. |
| `KHGIS_BRIDGE_TOKEN` | — | When set, `/run` needs `Authorization: Bearer <token>` (the panel's Token box). |
| `KHGIS_BRIDGE_MAX_MB` | `50` | Largest request or GeoTIFF passed on. |

## API

- `GET /health` → `{"ok": {"bridge": 1, "earthEngine": "…", "project": "…"}}` or `{"error": …}`.
- `POST /run` with `{"tool": "stack" | "samples" | "classify" | "signatures" | "auto", "params": {…}}`
  → `{"ok": {…, "files": [{"name", "url", "scale"}]}}` or `{"error": "…"}`.
- `GET /proxy?u=<Earth Engine download link>` → the GeoTIFF (Earth Engine's own hosts only), so a
  browser can read it.

The tools are the toolkit's: **stack** (Tool 1: a Sentinel-2, Landsat, Sentinel-1, fusion or
Satellite Embedding composite with its indices), **samples** (Tool 2: ESA WorldCover-stratified
points with Cochran's sample size and the toolkit's allocation, split train/validation),
**classify** (Tool 4: Random Forest, Gradient Tree Boost, CART or SVM, or clustering; the map
cleaned; accuracy with Olofsson et al. 2014's area-adjusted estimates), **signatures** (Tool 5:
class means and Jeffries-Matusita separability) and **auto** (the automated hierarchical Random
Forest on WorldCover, one year or a change between two).

`python -m unittest test_bridge` (in this folder) tests the bridge's arithmetic without Earth
Engine.

## Licence

GPL-2.0-or-later, like the toolkit (`gee_lulc_toolkit/LICENSE`). It runs as a separate program
from KHGIS (Apache-2.0), which talks to it over HTTP.
