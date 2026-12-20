# Razer Barracuda X Chroma – onderzoek en keuzes (20 december 2026)

Apparaat: USB `1532:0574` (dongle, MediaTek), één HID-interface, rapportbeschrijving van 518 bytes.
Die is byte voor byte gelijk aan die in [OpenRazer #2704](https://github.com/openrazer/openrazer/issues/2704).
Bij een andere lengte stuurt de app niets.

## Instellingen: rapport 0x02 (64 bytes)

```
vraag:     02 00 60 00 00 00 04   00 00 80 ID      ...          XOR(0..61) 00
instellen: 02 00 60 00 00 00 4+n  00 00 80 ID|0x80 00 n data... XOR(0..61) 00
antwoord:  02 02 60 .. .. .. ..   00 80 80 ID      01 n data... XOR(1..61) 00
melding:   02 0A 60 .. .. .. ..   00 80 80 ID      02 n data... XOR(1..61) 00
```

| ID | Wat | Gebruik in de app |
|---|---|---|
| `0x21` / `0x2A` | batterij / laadt op | lezen |
| `0x18` / `0x19` | sidetone aan / niveau 0–15 | lezen en instellen |
| `0x13` | EQ-stand (07 Game, 08 Music, 09 Movie, FF Custom) | alleen naar Custom |
| `0x15` | EQ-curve, 10 × int8 | alleen lezen |
| `0x20` / `0x55` | verbinding / microfoon gedempt | meldingen |
| `0x2C` | automatisch uit (minuten) | lezen en instellen (0, 15, 30); getest op deze koptelefoon |

Na elke instelling leest de app de waarde terug. Andere commando's worden geweigerd (`request` in `src/headset.rs`).

Bronnen: OpenRazer #2704 (opname van Synapse), [batterywatch](https://github.com/itayavra/batterywatch),
[Godera3/razer-headset-linux](https://github.com/Godera3/razer-headset-linux),
[Periphera](https://github.com/AUSSIEbattler96-AI/Periphera).

## Verlichting: HID LampArray

Zes zones. `36 00` = de app bepaalt de kleuren, `36 01` = de koptelefoon zelf, `34` = zes kleuren in één keer.
Losse rapporten per zone (`35`) negeert dit apparaat. OpenRGB gebruikt dezelfde rapporten.

## Keuzes van Kevin

- EQ via PipeWire in plaats van in de koptelefoon: ±12 dB is daar zeker haalbaar.
- De EQ van 19 december is omgerekend naar de preset "Mijn EQ" (gemiddeld 0,5 dB verschil).
- Geen achtergronddienst: effecten, terugzetten en batterijmelding werken alleen met de app open.
