"""Generate fictional invoice PDFs and exact decimal ground truth locally.

Usage: python make_invoices.py OUTPUT_DIRECTORY CHROME_EXECUTABLE
No network access or personal data is used.
"""
import html
import json
import subprocess
import sys
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path

output = Path(sys.argv[1]).resolve()
chrome = Path(sys.argv[2])
output.mkdir(parents=True, exist_ok=True)
cent = Decimal("0.01")
names = ["Çay", "Şeker", "Süt", "Önlük", "Üzüm", "İrmik", "Yoğurt", "Pirinç", "Zeytin", "Ekmek"]
items = []
for index in range(1, 31):
    quantity = index % 4 + 1
    price = Decimal(index * 3 + 10) + Decimal("0.25")
    discount_rate = Decimal("0.10") if index % 5 == 0 else Decimal(0)
    vat_rate = [Decimal("0.01"), Decimal("0.10"), Decimal("0.20")][index % 3]
    gross = (price * quantity).quantize(cent)
    discount = (gross * discount_rate).quantize(cent, rounding=ROUND_HALF_UP)
    subtotal = gross - discount
    vat = (subtotal * vat_rate).quantize(cent, rounding=ROUND_HALF_UP)
    items.append(dict(code=f"PRD{index:03}", barcode=f"869000000{index:04}",
                      name=f"{names[(index-1)%len(names)]} {index:02}",
                      quantity=quantity, unit="adet", price=str(price),
                      discount=str(discount), vat_rate=str(vat_rate),
                      subtotal=str(subtotal), vat=str(vat)))

subtotal = sum((Decimal(row["subtotal"]) for row in items), Decimal(0))
vat = sum((Decimal(row["vat"]) for row in items), Decimal(0))
manifest = {"number": "SNT-2026-042", "date": "14.12.2026",
            "seller": "Kurgusal Gıda Ltd.", "buyer": "Örnek Ticaret A.Ş.",
            "items": items, "subtotal": str(subtotal), "vat": str(vat),
            "total": str(subtotal + vat)}

def turkish(value):
    return f"{Decimal(str(value)):,.2f}".replace(",", "_").replace(".", ",").replace("_", ".")

def render(rows, page, pages):
    header = ("<tr><th>Kod</th><th>Barkod</th><th>Ürün</th><th>Miktar</th>"
              "<th>Birim fiyat</th><th>İndirim</th><th>KDV</th><th>Ara toplam</th></tr>")
    table = ""
    for item in rows:
        cells = [item["code"], item["barcode"], item["name"],
                 f'{item["quantity"]} {item["unit"]}', turkish(item["price"]),
                 turkish(item["discount"]), f'%{int(Decimal(item["vat_rate"])*100)}',
                 turkish(item["subtotal"])]
        table += "<tr>" + "".join(f"<td>{html.escape(str(cell))}</td>" for cell in cells) + "</tr>"
    footer = (f'<p>KDV hariç toplam: {turkish(subtotal)} TL · KDV toplamı: {turkish(vat)} TL'
              f' · Genel toplam: {turkish(subtotal + vat)} TL</p>') if page == pages else ""
    return (f'<section><h2>Fatura {manifest["number"]} · {manifest["date"]}</h2>'
            f'<p>Satıcı: {manifest["seller"]} · Alıcı: {manifest["buyer"]} · Sayfa {page}/{pages}</p>'
            f'<table><thead>{header}</thead><tbody>{table}</tbody></table>{footer}</section>')

for name, groups in [("single", [items]), ("multi", [items[:15], items[15:]])]:
    body = "".join(render(group, n + 1, len(groups)) for n, group in enumerate(groups))
    document = ('<!doctype html><html lang="tr"><meta charset="utf-8"><style>'
                '@page{size:A4;margin:9mm}body{font:9px Arial,sans-serif}h2{font-size:14px}'
                'section:not(:last-child){break-after:page}table{border-collapse:collapse;width:100%}'
                'th,td{border:1px solid #777;padding:2px 3px;text-align:left}p{margin:5px 0}'
                '</style><body>' + body + '</body></html>')
    page = output / (name + ".html")
    page.write_text(document, encoding="utf-8")
    target = output / (name + ".pdf")
    subprocess.run([str(chrome), "--headless", "--disable-gpu", "--disable-extensions",
                    "--disable-background-networking", "--no-proxy-server",
                    f"--user-data-dir={output / 'browser-profile'}",
                    "--no-pdf-header-footer", f"--print-to-pdf={target}", page.as_uri()],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if not target.is_file():
        raise RuntimeError("PDF generation failed")
(output / "ground-truth.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
transcript = output / "transcript.html"
transcript.write_text(
    '<!doctype html><html lang="tr"><meta charset="utf-8"><body>'
    '<h1>Örnek akademik kayıt</h1><table><tr><th>Dönem</th><th>Kod</th>'
    '<th>Ders</th><th>Kredi</th><th>AKTS</th><th>Not</th></tr>'
    + ''.join(f'<tr><td>{2024 + (i-1)//4} Güz</td><td>DRS{i:03}</td>'
              f'<td>Örnek Ders {i}</td><td>3</td><td>5</td><td>'
              f'{("AA","BB","CC","FF")[(i-1)%4]}</td></tr>' for i in range(1, 9))
    + '</table><p>Genel not ortalaması: 2,25</p></body></html>',
    encoding="utf-8",
)
subprocess.run([str(chrome), "--headless", "--disable-gpu", "--disable-extensions",
                "--disable-background-networking", "--no-proxy-server",
                f"--user-data-dir={output / 'browser-profile'}", "--no-pdf-header-footer",
                f"--print-to-pdf={output / 'transcript.pdf'}", transcript.as_uri()],
               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
ordinary = output / "ordinary.html"
ordinary.write_text(
    '<!doctype html><html lang="tr"><meta charset="utf-8"><body>'
    '<h1>Örnek rapor</h1><p>Proje kodu MAVİ-2026. Bu rapor yerel '
    'belge araması için hazırlanmıştır.</p></body></html>',
    encoding="utf-8",
)
subprocess.run([str(chrome), "--headless", "--disable-gpu", "--disable-extensions",
                "--disable-background-networking", "--no-proxy-server",
                f"--user-data-dir={output / 'browser-profile'}", "--no-pdf-header-footer",
                f"--print-to-pdf={output / 'ordinary.pdf'}", ordinary.as_uri()],
               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
print("Generated fictional invoices, transcript and ordinary report.")
