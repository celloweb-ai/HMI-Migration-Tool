"""Create a deterministic, neutral Experion-style raster fixture (no customer data)."""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]

def create_demo(destination=None):
    destination = destination or ROOT / "assets/Demo_Separacao.jpg"
    image = Image.new("RGB", (1600, 1000), "#C0C0C0")
    draw = ImageDraw.Draw(image)
    font_path = ROOT / "runtime/models/NotoSans-Regular.ttf"
    font = lambda size: ImageFont.truetype(str(font_path), size)
    draw.rectangle((0, 0, 1599, 58), fill="#D9D9D9", outline="#858585", width=2)
    draw.text((28, 12), "UNIDADE DEMO / SEPARAÇÃO DE GÁS", font=font(25), fill="#242424")
    draw.text((1280, 18), "TELA DEMO 001", font=font(17), fill="#444444")
    draw.rectangle((1160, 80, 1545, 119), fill="#D9D9D9", outline="#858585")
    draw.text((1171, 87), "SHOW STATUS   CTRL:LOCAL", font=font(17), fill="#343434")
    draw.rounded_rectangle((680, 250, 1050, 790), radius=110, fill="#C0C0C0", outline="#505050", width=3)
    draw.text((790, 466), "V-201", font=font(31), fill="#222222")
    draw.text((722, 518), "VASO SEPARADOR", font=font(22), fill="#444444")
    draw.line((65, 320, 680, 320), fill="#505050", width=4)
    draw.polygon([(680, 320), (666, 311), (666, 329)], fill="#505050")
    draw.line((1050, 320, 1515, 320), fill="#505050", width=4)
    draw.line((1050, 670, 1210, 670, 1210, 840, 1515, 840), fill="#505050", width=4)
    draw.ellipse((1168, 798, 1252, 882), fill="#C0C0C0", outline="#505050", width=3)
    draw.polygon([(1195, 817), (1230, 840), (1195, 863)], fill="#858585")
    draw.text((1158, 908), "P-201A", font=font(24), fill="#222222")
    draw.text((68, 269), "GÁS DE ENTRADA", font=font(22), fill="#333333")
    draw.text((1280, 268), "GÁS DE SAÍDA", font=font(22), fill="#333333")
    draw.text((1300, 888), "CONDENSADO", font=font(22), fill="#333333")
    for tag, value, unit, box in [
        ("PT-201A", "14.85", "barg", (1100, 168, 1520, 228)),
        ("TT-204", "68.2", "°C", (100, 430, 575, 492)),
        ("LT-201", "54.0", "%", (100, 585, 575, 647)),
        ("ST-201", "1780", "rpm", (1100, 690, 1520, 751)),
    ]:
        x0,y0,x1,y1=box
        draw.rectangle(box, fill="#DDDDDD", outline="#858585", width=2)
        draw.text((x0+15,y0+13),tag,font=font(25),fill="#2E2E2E")
        draw.text((x0+210,y0+11),value,font=font(29),fill="#202020")
        draw.text((x1-65,y0+17),unit,font=font(19),fill="#444444")
    draw.rectangle((555, 290, 620, 315), fill="#DDDDDD", outline="#D52F2F")
    draw.text((563,291),"PSD",font=font(16),fill="#D52F2F")
    draw.text((224, 540), "TEMPERATURA", font=font(19), fill="#4B4B4B")
    draw.text((233, 692), "NÍVEL", font=font(19), fill="#4B4B4B")
    image.save(destination, quality=98, subsampling=0)
    return image

if __name__ == "__main__":
    create_demo()
