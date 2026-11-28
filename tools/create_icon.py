"""Render the original vector mark into PNG/Windows ICO development assets."""
from pathlib import Path
import os
os.environ.setdefault("QT_QPA_PLATFORM","offscreen")
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtGui import QImage,QPainter
from PIL import Image
root=Path(__file__).resolve().parents[1]
canvas=QImage(1024,1024,QImage.Format.Format_ARGB32);canvas.fill(0)
painter=QPainter(canvas);QSvgRenderer(str(root/"assets/app-icon.svg")).render(painter);painter.end()
canvas.save(str(root/"assets/app-icon.png"))
image=Image.open(root/"assets/app-icon.png").convert("RGBA").resize((512,512),Image.Resampling.LANCZOS)
image.save(root/"assets/app-icon.png")
image.save(root/"assets/app-icon.ico",sizes=[(16,16),(20,20),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
print("Rendered original icon in PNG and multi-resolution ICO")
