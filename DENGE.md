# Tosba · Seviye başına savaş dengesi

Her satır aynı seviyedeki iki yaratığın sabit başlangıç canını ve tek oyuncuyla ölçülen süreleri gösterir. Dört sınıfın ortalaması **59,88 saniye**. Ekipman iyileştiğinde veya oyuncular birlikte saldırdığında aynı canavar daha hızlı yenilebilir. Boss için taban HP 1,5 ile, dünya bossu için 2,25 ile çarpılır ve aşağı yuvarlanır.

## Ölçüm yöntemi

- Sunucunun gerçek savaş koduyla her seviye, sınıf ve normal yaratık için 64 av çalıştırıldı. Toplam 51.200 avda süre ilk vuruşla başlar. Yaklaşma süresi hariç, ölüm ve dirilme dahil. Kritik vuruşlar nedeniyle tekrarlar arasında fark olur.
- Referans ekipman bir tasarım varsayımıdır. Her deneme tam canla ve o seviyede açılmış en yüksek yetenekle başlar. Ekipmanlar aynı nadirlik ve geliştirme seviyesindedir. Sunucu kuşanma şartları da denetlenir.
- Adet sütunu şu sıradan kaç parça alındığını gösterir. Silah, gövde, bot, kask, eldiven, pantolon, sol el, pelerin, kolye, ilk yüzük, küpe, ikinci yüzük, kanat, tılsım, aura.
- Parça gücü 2 + 3 × nadirlik sırası + 2 × geliştirme seviyesidir. Common sıfırdan başlar. Silah tam güç, diğer parçalar saldırıya beşte bir güç verir. Kesirler aşağı yuvarlanır. Savunma, silah dışındaki toplam gücün yarısı ile taban savunmanın toplamıdır.
- Yalnızca [sabit HP tablosu](src/server/mob_hp.rs) çalışma sırasında kullanılır. Ölçümü yenilemek için sunucu testlerinden **spawn_health_worksheet** çalıştırılır.

## Seviye 1–10

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2 | Common +0 | 2 | 17 | 5 | Toprak Solucanı | 1210 | Yeşil Tırtıl | 1260 |
| 2 | 3 | Common +0 | 2 | 20 | 7 | Bahçe Salyangozu | 1456 | Yaprak Böceği | 1516 |
| 3 | 3 | Common +1 | 4 | 25 | 10 | Tarla Faresi | 1827 | Arap Tavşanı | 1902 |
| 4 | 4 | Common +1 | 4 | 28 | 13 | Boz Kurt | 2033 | Çöl Tilkisi | 2115 |
| 5 | 4 | Uncommon +1 | 7 | 37 | 18 | Uçan Sincap | 3125 | Mirket | 3252 |
| 6 | 5 | Uncommon +1 | 7 | 41 | 23 | Çayır Yarasası | 3480 | Meyve Yarasası | 3622 |
| 7 | 5 | Uncommon +1 | 7 | 44 | 24 | Benekli Geko | 3690 | Kör Semender | 3840 |
| 8 | 6 | Uncommon +2 | 9 | 50 | 33 | Keşiş Yengeci | 4319 | Zıplayan Örümcek | 4496 |
| 9 | 6 | Uncommon +2 | 9 | 53 | 34 | Bokböceği | 4578 | Geyik Böceği | 4765 |
| 10 | 7 | Uncommon +2 | 9 | 57 | 40 | Dev Karınca | 4913 | Kızıl Geyik Böceği | 5113 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 1 | 61,55 | 55,92 | 61,97 | 58,69 | 59,53 |
| 2 | 62,15 | 56,8 | 62,05 | 58,96 | 59,99 |
| 3 | 62,62 | 57,14 | 62,12 | 59,73 | 60,4 |
| 4 | 62,3 | 57,17 | 62,46 | 59,59 | 60,38 |
| 5 | 64,81 | 54,05 | 56,3 | 64,47 | 59,91 |
| 6 | 65,12 | 52,56 | 53,98 | 65,3 | 59,24 |
| 7 | 64,35 | 51,98 | 55,25 | 64,24 | 58,95 |
| 8 | 65,84 | 53,41 | 54,77 | 65,8 | 59,95 |
| 9 | 66,14 | 53,08 | 54,67 | 65,82 | 59,93 |
| 10 | 65,76 | 52,98 | 54,87 | 65,95 | 59,89 |

## Seviye 11–20

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 11 | 7 | Uncommon +2 | 9 | 60 | 41 | Deniz Papağanı | 5188 | Quetzal | 5399 |
| 12 | 7 | Rare +2 | 12 | 72 | 51 | Tembel Hayvan | 6195 | Kutup Tavşanı | 6449 |
| 13 | 7 | Rare +2 | 12 | 75 | 52 | Kaya Damantı | 6473 | Uçan Lemur | 6737 |
| 14 | 7 | Rare +2 | 12 | 78 | 53 | Orkide Mantisi | 6748 | Bukalemun | 7024 |
| 15 | 8 | Rare +2 | 12 | 83 | 60 | Ok Kurbağası | 7360 | Ateş Semenderi | 7660 |
| 16 | 8 | Rare +2 | 12 | 86 | 61 | Yakalı Kertenkele | 7626 | Sakallı Agama | 7937 |
| 17 | 8 | Rare +3 | 14 | 91 | 69 | Yeşil Basilisk | 8043 | Mavi Dilli Skink | 8371 |
| 18 | 8 | Rare +3 | 14 | 94 | 70 | Kakım | 8328 | Çöl Koşarı | 8668 |
| 19 | 8 | Rare +3 | 14 | 97 | 71 | Kızıl Panda | 8626 | Kapibara | 8978 |
| 20 | 9 | Rare +3 | 14 | 102 | 79 | Dikenli Tosba | 9050 | Pangolin | 9420 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 11 | 66,17 | 53,77 | 54,79 | 66,34 | 60,27 |
| 12 | 66,05 | 52,8 | 54,5 | 65,7 | 59,76 |
| 13 | 65,8 | 53,62 | 55,12 | 65,91 | 60,11 |
| 14 | 66,2 | 53,03 | 54,96 | 66,38 | 60,14 |
| 15 | 63,22 | 48,82 | 63,62 | 63,52 | 59,8 |
| 16 | 63,3 | 48,66 | 63,74 | 63,42 | 59,78 |
| 17 | 63,43 | 48,23 | 63,67 | 63,39 | 59,68 |
| 18 | 63,34 | 48,52 | 63,18 | 63,38 | 59,61 |
| 19 | 63,65 | 48,52 | 63,7 | 63,8 | 59,92 |
| 20 | 63,74 | 48,41 | 63,54 | 63,83 | 59,88 |

## Seviye 21–30

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 21 | 9 | Rare +3 | 14 | 105 | 80 | Armadillo | 9312 | Karıncayiyen | 9693 |
| 22 | 9 | Rare +3 | 14 | 108 | 81 | Nautilus | 9587 | At Nalı Yengeci | 9978 |
| 23 | 9 | Rare +3 | 14 | 111 | 82 | Kaya Yengeci | 9871 | Dev İzopod | 10274 |
| 24 | 9 | Rare +4 | 16 | 124 | 91 | Turuncu Çıyan | 10999 | Böğü | 11448 |
| 25 | 10 | Rare +4 | 16 | 130 | 100 | Kum Akrebi | 11542 | İmparator Akrep | 12013 |
| 26 | 10 | Rare +4 | 16 | 133 | 101 | Leş Böceği | 11799 | İbrik Otu | 12281 |
| 27 | 10 | Rare +4 | 16 | 136 | 102 | Yeşil İguana | 12051 | Dikenli Kertenkele | 12543 |
| 28 | 10 | Rare +4 | 16 | 139 | 103 | Boynuzgaga | 12337 | Kuğu | 12841 |
| 29 | 10 | Rare +4 | 16 | 142 | 104 | Benekli Kedi | 12611 | Çakal | 13125 |
| 30 | 11 | Rare +4 | 16 | 148 | 113 | Çıngıraklı | 13833 | Mercan Yılanı | 14397 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 21 | 63,34 | 48,74 | 63,52 | 63,54 | 59,79 |
| 22 | 63,54 | 48,28 | 63,62 | 63,48 | 59,73 |
| 23 | 63,57 | 48,87 | 63,75 | 63,59 | 59,95 |
| 24 | 63,04 | 48,3 | 63,44 | 63,21 | 59,5 |
| 25 | 63,84 | 48,38 | 63,41 | 63,65 | 59,82 |
| 26 | 63,41 | 48,23 | 63,69 | 63,32 | 59,66 |
| 27 | 63,63 | 48,27 | 63,55 | 63,27 | 59,68 |
| 28 | 63,52 | 48,82 | 63,36 | 63,75 | 59,86 |
| 29 | 63,81 | 48,66 | 63,59 | 63,55 | 59,9 |
| 30 | 63,66 | 57,58 | 55,2 | 63,49 | 59,98 |

## Seviye 31–40

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 31 | 11 | Rare +4 | 16 | 151 | 114 | Tapir | 14156 | Okapi | 14734 |
| 32 | 11 | Epic +4 | 19 | 157 | 130 | Alageyik | 14694 | Misk Geyiği | 15295 |
| 33 | 11 | Epic +4 | 19 | 160 | 131 | Antilop | 14999 | Dağ Keçisi | 15611 |
| 34 | 11 | Epic +4 | 19 | 163 | 132 | Sekreter Kuşu | 15202 | Pabuçgaga | 15822 |
| 35 | 11 | Epic +4 | 19 | 166 | 133 | Kar Baykuşu | 15551 | Kızıl Çaylak | 16186 |
| 36 | 11 | Epic +4 | 19 | 169 | 134 | Gökdoğan | 15805 | Balık Kartalı | 16450 |
| 37 | 11 | Epic +4 | 19 | 172 | 135 | Sakallı Akbaba | 16116 | Kızıl Akbaba | 16773 |
| 38 | 12 | Epic +4 | 19 | 178 | 145 | Bal Porsuğu | 16702 | Tasmanya Canavarı | 17384 |
| 39 | 12 | Epic +4 | 19 | 181 | 146 | Yaban Domuzu | 16892 | Düğmeli Domuz | 17582 |
| 40 | 12 | Epic +5 | 21 | 197 | 158 | Dağ Koçu | 18443 | Yelkenli Kertenkele | 19196 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 31 | 63,75 | 58,27 | 55,53 | 63,6 | 60,29 |
| 32 | 63,62 | 57,59 | 55,38 | 63,73 | 60,08 |
| 33 | 63,49 | 57,59 | 55,4 | 63,3 | 59,95 |
| 34 | 63,61 | 57,16 | 55,32 | 62,55 | 59,66 |
| 35 | 63,54 | 57,43 | 55,31 | 63,55 | 59,96 |
| 36 | 63,41 | 57,32 | 55,39 | 63,12 | 59,81 |
| 37 | 63,51 | 57,29 | 55,15 | 63,25 | 59,8 |
| 38 | 63,41 | 57,93 | 55,48 | 63,82 | 60,16 |
| 39 | 63,45 | 57,33 | 55,26 | 63,16 | 59,8 |
| 40 | 63,41 | 57,43 | 55,23 | 63,56 | 59,91 |

## Seviye 41–50

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 41 | 12 | Epic +5 | 21 | 200 | 159 | Öküzbaşlı Antilop | 18726 | Ren Geyiği | 19490 |
| 42 | 12 | Epic +5 | 21 | 203 | 160 | Mandril | 19038 | Tepeli Devekuşu | 19816 |
| 43 | 12 | Epic +5 | 21 | 206 | 161 | Benekli Sırtlan | 19285 | Çizgili Sırtlan | 20073 |
| 44 | 12 | Epic +5 | 21 | 209 | 162 | Vaşak | 19590 | Karakulak | 20389 |
| 45 | 12 | Epic +5 | 21 | 212 | 163 | Varan | 19883 | Isırgan Kaplumbağa | 20694 |
| 46 | 13 | Epic +5 | 21 | 219 | 175 | Kaya Kartalı | 20523 | Harpi Kartalı | 21361 |
| 47 | 13 | Epic +5 | 21 | 222 | 176 | Mavi Ahtapot | 20777 | Müren | 21626 |
| 48 | 13 | Epic +5 | 21 | 225 | 177 | Piton | 21041 | Kral Kobra | 21900 |
| 49 | 13 | Epic +5 | 21 | 228 | 178 | Yaban Atı | 21335 | Kızıl Geyik | 22206 |
| 50 | 13 | Legendary +5 | 24 | 234 | 197 | Boğucu Sarmaşık | 23924 | Dişli Mantis | 24900 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 41 | 63,6 | 57,12 | 54,82 | 63,54 | 59,77 |
| 42 | 63,52 | 57,7 | 55,39 | 63,59 | 60,05 |
| 43 | 63,52 | 58,09 | 54,89 | 63,41 | 59,98 |
| 44 | 63,55 | 57,47 | 55,02 | 63,84 | 59,97 |
| 45 | 63,41 | 57,76 | 55,59 | 63,56 | 60,08 |
| 46 | 63,6 | 57,63 | 55,35 | 63,66 | 60,06 |
| 47 | 63,34 | 57,7 | 55,11 | 62,99 | 59,79 |
| 48 | 63,54 | 57,89 | 55,33 | 63,55 | 60,08 |
| 49 | 63,11 | 57,74 | 54,91 | 63,2 | 59,74 |
| 50 | 65,69 | 43,13 | 65,38 | 65,24 | 59,86 |

## Seviye 51–60

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 51 | 13 | Legendary +5 | 24 | 237 | 198 | Kutup Porsuğu | 24185 | And Kondoru | 25172 |
| 52 | 13 | Legendary +5 | 24 | 240 | 199 | Çita | 24508 | Bulutlu Pars | 25509 |
| 53 | 13 | Legendary +5 | 24 | 243 | 200 | Puma | 24867 | Dişi Aslan | 25882 |
| 54 | 14 | Legendary +5 | 24 | 250 | 213 | Kara Panter | 25521 | Jaguar | 26563 |
| 55 | 14 | Legendary +5 | 24 | 253 | 214 | Manda | 25844 | Misk Öküzü | 26899 |
| 56 | 14 | Legendary +5 | 24 | 256 | 215 | Komodo Ejderi | 26146 | Gavyal | 27214 |
| 57 | 14 | Legendary +5 | 24 | 259 | 216 | Fil Foku | 26434 | Mors | 27513 |
| 58 | 14 | Legendary +5 | 24 | 262 | 217 | Afrika Mandası | 26771 | Gaur | 27864 |
| 59 | 14 | Legendary +5 | 24 | 265 | 218 | Kılıç Diş | 27099 | Mastodon | 28205 |
| 60 | 14 | Legendary +6 | 26 | 283 | 232 | Alev Ejderi | 28951 | Asya Fili | 30134 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 51 | 65,86 | 43,09 | 65,62 | 65,62 | 60,05 |
| 52 | 65,46 | 43,03 | 65,69 | 65,74 | 59,98 |
| 53 | 65,74 | 43,14 | 65,38 | 65,66 | 59,98 |
| 54 | 65,49 | 42,96 | 65,66 | 65,7 | 59,95 |
| 55 | 65,86 | 43 | 65,68 | 65,17 | 59,93 |
| 56 | 65,16 | 43,09 | 65,48 | 65,94 | 59,92 |
| 57 | 65,29 | 43,1 | 65,7 | 65,73 | 59,96 |
| 58 | 65,47 | 43,06 | 65,71 | 65,69 | 59,98 |
| 59 | 65,81 | 43,16 | 65,52 | 65,34 | 59,96 |
| 60 | 65,81 | 43,09 | 65,4 | 65,47 | 59,94 |

## Seviye 61–70

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 61 | 14 | Legendary +6 | 26 | 286 | 233 | Bıçak Penguen | 29217 | Deniz Aslanı | 30410 |
| 62 | 15 | Legendary +6 | 26 | 294 | 247 | Kutup Kurdu | 29989 | Kar Leoparı | 31212 |
| 63 | 15 | Legendary +6 | 26 | 297 | 248 | Buzul Yengeci | 30298 | Sığın | 31536 |
| 64 | 15 | Legendary +6 | 26 | 300 | 249 | Kutup Ayısı | 30649 | Sibirya Kaplanı | 31900 |
| 65 | 15 | Legendary +6 | 26 | 303 | 250 | Tundra Bizonu | 30896 | Dev Bizon | 32158 |
| 66 | 15 | Legendary +6 | 26 | 306 | 251 | Donmuş Hayalet | 31207 | Tüylü Gergedan | 32480 |
| 67 | 15 | Legendary +6 | 26 | 309 | 252 | Buz Trolü | 31544 | Tüylü Mamut | 32832 |
| 68 | 15 | Legendary +6 | 26 | 312 | 253 | Beyaz Gergedan | 31940 | Afrika Fili | 33244 |
| 69 | 15 | Legendary +6 | 26 | 315 | 254 | Bozkır Mastodonu | 32114 | Dev Yaban Domuzu | 33426 |
| 70 | 15 | Legendary +7 | 28 | 320 | 269 | Buz Kraken | 32674 | Dev Kalamar | 34007 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 61 | 65,89 | 42,86 | 65,44 | 65,27 | 59,86 |
| 62 | 65,48 | 42,81 | 65,16 | 65,46 | 59,73 |
| 63 | 65,54 | 43,09 | 65,66 | 65,27 | 59,89 |
| 64 | 65,7 | 43,12 | 65,76 | 65,69 | 60,07 |
| 65 | 65,44 | 42,94 | 65,45 | 65,42 | 59,81 |
| 66 | 65,55 | 42,92 | 65,89 | 65,47 | 59,96 |
| 67 | 65,91 | 43,04 | 65,5 | 65,55 | 60 |
| 68 | 65,42 | 43,08 | 65,23 | 65,35 | 59,77 |
| 69 | 65,23 | 42,91 | 65,06 | 65,37 | 59,64 |
| 70 | 65,34 | 42,93 | 65,54 | 65,43 | 59,81 |

## Seviye 71–80

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 71 | 15 | Legendary +7 | 28 | 323 | 270 | Timsah | 33025 | Yeşil Anakonda | 34373 |
| 72 | 15 | Legendary +7 | 28 | 326 | 271 | Dağ Gorili | 33246 | Su Aygırı | 34603 |
| 73 | 15 | Legendary +7 | 28 | 329 | 272 | Bengal Kaplanı | 33528 | Beyaz Aslan | 34897 |
| 74 | 15 | Legendary +7 | 28 | 332 | 273 | Dehşet Kuşu | 33865 | Kılıç Dişli Kedi | 35247 |
| 75 | 15 | Legendary +7 | 28 | 335 | 274 | Argentavis | 36017 | Dev Boa | 37487 |
| 76 | 15 | Legendary +7 | 28 | 338 | 275 | Ankilozor | 36420 | Dev Yer Tembeli | 37907 |
| 77 | 15 | Legendary +7 | 28 | 341 | 276 | Triseratops | 36800 | Brakiyozor | 38303 |
| 78 | 15 | Legendary +7 | 28 | 344 | 277 | Spinozor | 36954 | Allozor | 38463 |
| 79 | 15 | Legendary +7 | 28 | 347 | 278 | Yıldırım Şahini | 37458 | Tiranozor | 38987 |
| 80 | 15 | Mythic +7 | 31 | 367 | 300 | Kaya Ejderi | 39474 | Alev Anka | 41086 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 71 | 65,75 | 43,17 | 65,58 | 65,47 | 59,99 |
| 72 | 65,62 | 43,02 | 65,34 | 65,52 | 59,88 |
| 73 | 65,45 | 42,98 | 65,28 | 65,38 | 59,77 |
| 74 | 65,16 | 42,97 | 64,95 | 65,45 | 59,63 |
| 75 | 65,31 | 51,42 | 56,42 | 65,1 | 59,56 |
| 76 | 65,41 | 51,77 | 56,38 | 65,73 | 59,82 |
| 77 | 65,72 | 52,28 | 56,33 | 65,75 | 60,02 |
| 78 | 65,47 | 52,33 | 56,1 | 65,62 | 59,88 |
| 79 | 66,02 | 51,98 | 56,25 | 65,57 | 59,95 |
| 80 | 65,45 | 52,5 | 56,17 | 65,55 | 59,92 |

## Seviye 81–90

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 81 | 15 | Mythic +7 | 31 | 370 | 301 | Korkuluk | 39867 | Maskeli Göçebe | 41494 |
| 82 | 15 | Mythic +7 | 31 | 373 | 302 | Veba Maskesi | 40058 | Cadı Kafatası | 41694 |
| 83 | 15 | Mythic +7 | 31 | 376 | 303 | Hayalet At | 40466 | Hayalet Kedi | 42118 |
| 84 | 15 | Mythic +7 | 31 | 379 | 304 | İskelet Kılıççı | 40798 | Kemik Okçu | 42463 |
| 85 | 15 | Mythic +7 | 31 | 382 | 305 | Zincir Hayaleti | 41069 | Kemik Yılan | 42745 |
| 86 | 15 | Mythic +7 | 31 | 385 | 306 | Piston Goril | 41377 | Android Samuray | 43066 |
| 87 | 15 | Mythic +7 | 31 | 388 | 307 | Cehennem Tazısı | 41781 | Boynuzlu Domuz | 43486 |
| 88 | 15 | Mythic +7 | 31 | 391 | 308 | Alev Okçusu | 41976 | Köz Cadısı | 43690 |
| 89 | 15 | Mythic +7 | 31 | 394 | 309 | Başsız Süvari | 42430 | Lanetli Şövalye | 44161 |
| 90 | 15 | Mythic +8 | 33 | 399 | 324 | Ölü Kral | 42861 | Kemik Minotor | 44610 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 81 | 65,34 | 52,15 | 56,44 | 65,52 | 59,86 |
| 82 | 65,28 | 52,05 | 56,11 | 65,32 | 59,69 |
| 83 | 65,4 | 52,26 | 56,27 | 65,75 | 59,92 |
| 84 | 65,48 | 52,74 | 56,01 | 65,88 | 60,03 |
| 85 | 65,48 | 51,83 | 56,1 | 65,68 | 59,77 |
| 86 | 65,1 | 51,56 | 56,16 | 65,32 | 59,53 |
| 87 | 65,5 | 52,09 | 56,45 | 65,73 | 59,94 |
| 88 | 65,41 | 52,18 | 55,77 | 65,34 | 59,68 |
| 89 | 66,07 | 52,16 | 56,3 | 65,63 | 60,04 |
| 90 | 65,27 | 51,81 | 56,24 | 65,41 | 59,68 |

## Seviye 91–100

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 91 | 15 | Mythic +8 | 33 | 402 | 325 | Uzay Örümceği | 43435 | Tutulma Kelebeği | 45208 |
| 92 | 15 | Mythic +8 | 33 | 405 | 326 | Eter Vatozu | 43692 | Gece Çörteni | 45475 |
| 93 | 15 | Mythic +8 | 33 | 408 | 327 | Kâbus Soytarısı | 44058 | Dikişli Dev | 45856 |
| 94 | 15 | Mythic +8 | 33 | 411 | 328 | Kanatlı İblis | 44232 | Kanatlı Mürit | 46037 |
| 95 | 15 | Mythic +8 | 33 | 414 | 329 | Kızıl İblis | 44483 | Zincir İblisi | 46300 |
| 96 | 15 | Mythic +8 | 33 | 417 | 330 | Cehennem Şövalyesi | 44839 | Volkan Efendisi | 46670 |
| 97 | 15 | Mythic +8 | 33 | 420 | 331 | Ruh Biçen | 45335 | Vampir Lord | 47186 |
| 98 | 15 | Mythic +8 | 33 | 423 | 332 | Gölge İblisi | 45525 | Ay İblisi | 47384 |
| 99 | 15 | Mythic +8 | 33 | 426 | 333 | İskelet Ejder | 46086 | Altın Ejder | 47966 |
| 100 | 15 | Mythic +9 | 35 | 445 | 348 | Boşluk Hükümdarı | 47979 | Göksel Dehşet | 49938 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 91 | 65,99 | 51,92 | 56,38 | 65,7 | 60 |
| 92 | 65,56 | 52,61 | 56,2 | 65,35 | 59,93 |
| 93 | 65,97 | 51,7 | 56,5 | 65,87 | 60,01 |
| 94 | 65,49 | 52,45 | 56,12 | 65,59 | 59,91 |
| 95 | 65,34 | 52,03 | 56,08 | 65,84 | 59,82 |
| 96 | 65,49 | 52,2 | 56,33 | 65,69 | 59,93 |
| 97 | 65,7 | 52,45 | 56,38 | 65,86 | 60,1 |
| 98 | 65,37 | 52 | 56,2 | 65,55 | 59,78 |
| 99 | 65,97 | 52,51 | 56,43 | 65,86 | 60,19 |
| 100 | 66,27 | 52,4 | 56,19 | 66,03 | 60,22 |
