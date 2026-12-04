# KHGIS GEE bridge: the GEE LULC Toolkit's Earth Engine work as a small web service.
# Build from the repository root: docker build -f packaging/gee-bridge/Dockerfile -t khgis-gee-bridge .
FROM python:3.12-slim
WORKDIR /app
COPY packaging/gee-bridge/requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt
COPY packaging/gee-bridge/khgis_gee_bridge.py .
COPY packaging/gee-bridge/gee_lulc_toolkit ./gee_lulc_toolkit
ENV PORT=8080
EXPOSE 8080
CMD ["python", "khgis_gee_bridge.py"]
