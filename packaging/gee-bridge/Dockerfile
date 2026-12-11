# KHGIS GEE bridge: the GEE LULC Toolkit's Earth Engine work as a small web service.
# Built from this folder: docker build -t khgis-gee-bridge packaging/gee-bridge
# (or deployed from it: gcloud run deploy khgis-gee-bridge --source packaging/gee-bridge …).
FROM python:3.12-slim
WORKDIR /app
COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt
COPY khgis_gee_bridge.py recipes.py ./
COPY gee_lulc_toolkit ./gee_lulc_toolkit
ENV PORT=8080
EXPOSE 8080
CMD ["python", "khgis_gee_bridge.py"]
