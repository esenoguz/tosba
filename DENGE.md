# Tosba · Seviye başına savaş dengesi

Her satır aynı seviyedeki iki yaratığın sabit başlangıç canını ve tek oyuncuyla ölçülen süreleri gösterir. Dört sınıfın ortalaması **60,02 saniye**. Ekipman iyileştiğinde veya oyuncular birlikte saldırdığında aynı canavar daha hızlı yenilebilir. Boss için taban HP 1,5 ile, dünya bossu için 2,25 ile çarpılır ve aşağı yuvarlanır.

## Ölçüm yöntemi

- Sunucunun gerçek savaş koduyla her seviye, sınıf ve normal yaratık için 64 av çalıştırıldı. Toplam 51.200 avda süre ilk vuruşla başlar. Yaklaşma süresi hariç, ölüm ve dirilme dahil. Kritik vuruşlar nedeniyle tekrarlar arasında fark olur.
- Referans ekipman bir tasarım varsayımıdır. Her deneme tam canla, mini ejderha ve o seviyede açılmış en yüksek yetenekle başlar. Ekipmanlar aynı nadirlik ve geliştirme seviyesindedir. Sunucu kuşanma şartları da denetlenir.
- Adet sütunu şu sıradan kaç parça alındığını gösterir. Silah, gövde, bot, kask, eldiven, pantolon, sol el, pelerin, kolye, ilk yüzük, küpe, ikinci yüzük, kanat, tılsım, aura.
- Parça gücü 2 + 3 × nadirlik sırası + 2 × geliştirme seviyesidir. Common sıfırdan başlar. Silah tam güç, diğer parçalar saldırıya beşte bir güç verir. Kesirler aşağı yuvarlanır. Savunma, silah dışındaki toplam gücün yarısı ile taban savunmanın toplamıdır.
- Yalnızca [sabit HP tablosu](src/server/mob_hp.rs) çalışma sırasında kullanılır. Ölçümü yenilemek için sunucu testlerinden **spawn_health_worksheet** çalıştırılır.

## Seviye 1–10

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2 | Common +0 | 2 | 19 | 5 | 0 | Toprak Solucanı | 1504 | Yeşil Tırtıl | 1566 |
| 2 | 3 | Common +0 | 2 | 22 | 7 | 0 | Bahçe Salyangozu | 1754 | Yaprak Böceği | 1826 |
| 3 | 3 | Common +1 | 4 | 27 | 10 | 0 | Tarla Faresi | 2146 | Arap Tavşanı | 2234 |
| 4 | 4 | Common +1 | 4 | 30 | 13 | 0 | Boz Kurt | 2416 | Çöl Tilkisi | 2514 |
| 5 | 4 | Uncommon +1 | 7 | 39 | 18 | 0 | Uçan Sincap | 3533 | Mirket | 3677 |
| 6 | 5 | Uncommon +1 | 7 | 43 | 23 | 0 | Çayır Yarasası | 3925 | Meyve Yarasası | 4085 |
| 7 | 5 | Uncommon +1 | 7 | 46 | 24 | 0 | Benekli Geko | 4180 | Kör Semender | 4350 |
| 8 | 6 | Uncommon +2 | 9 | 52 | 33 | 0 | Keşiş Yengeci | 4836 | Zıplayan Örümcek | 5034 |
| 9 | 6 | Uncommon +2 | 9 | 55 | 34 | 0 | Bokböceği | 5081 | Geyik Böceği | 5289 |
| 10 | 7 | Uncommon +2 | 9 | 59 | 40 | 0 | Dev Karınca | 5454 | Kızıl Geyik Böceği | 5676 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 1 | 62 | 56,41 | 61,85 | 58,65 | 59,73 |
| 2 | 62,48 | 56,52 | 62,25 | 59,13 | 60,09 |
| 3 | 62,51 | 56,75 | 61,84 | 58,85 | 59,99 |
| 4 | 62,53 | 56,69 | 62,45 | 59,27 | 60,24 |
| 5 | 62,88 | 52,82 | 60,87 | 63,29 | 59,96 |
| 6 | 63,59 | 51,38 | 60,84 | 63,78 | 59,90 |
| 7 | 63,21 | 52,12 | 60,85 | 63,08 | 59,81 |
| 8 | 64,41 | 52,75 | 59,05 | 64,34 | 60,14 |
| 9 | 64,09 | 51,65 | 58,84 | 64,46 | 59,76 |
| 10 | 64,35 | 52,51 | 59,16 | 63,95 | 59,99 |

## Seviye 11–20

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 11 | 7 | Uncommon +2 | 9 | 62 | 41 | 0 | Deniz Papağanı | 5748 | Quetzal | 5982 |
| 12 | 7 | Rare +2 | 12 | 74 | 51 | 0 | Tembel Hayvan | 6884 | Kutup Tavşanı | 7166 |
| 13 | 7 | Rare +2 | 12 | 77 | 52 | 0 | Kaya Damantı | 7149 | Uçan Lemur | 7441 |
| 14 | 7 | Rare +2 | 12 | 83 | 53 | 1 | Orkide Mantisi | 7972 | Bukalemun | 8298 |
| 15 | 8 | Rare +2 | 12 | 88 | 60 | 1 | Ok Kurbağası | 8722 | Ateş Semenderi | 9078 |
| 16 | 8 | Rare +2 | 12 | 91 | 61 | 1 | Yakalı Kertenkele | 8967 | Sakallı Agama | 9333 |
| 17 | 8 | Rare +3 | 14 | 96 | 69 | 1 | Yeşil Basilisk | 9506 | Mavi Dilli Skink | 9894 |
| 18 | 8 | Rare +3 | 14 | 99 | 70 | 1 | Kakım | 9741 | Çöl Koşarı | 10139 |
| 19 | 8 | Rare +3 | 14 | 102 | 71 | 1 | Kızıl Panda | 10099 | Kapibara | 10511 |
| 20 | 9 | Rare +3 | 14 | 107 | 79 | 1 | Dikenli Tosba | 10564 | Pangolin | 10996 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 11 | 64,51 | 52,29 | 59,03 | 64,4 | 60,06 |
| 12 | 64,77 | 52,34 | 59,23 | 64,66 | 60,25 |
| 13 | 64,44 | 52,47 | 59,14 | 64,31 | 60,09 |
| 14 | 63,82 | 52,14 | 61,32 | 63,91 | 60,30 |
| 15 | 62,05 | 54,1 | 62,06 | 62,16 | 60,09 |
| 16 | 62,16 | 54,15 | 62,08 | 62,29 | 60,17 |
| 17 | 61,96 | 54,23 | 61,87 | 62,13 | 60,05 |
| 18 | 61,85 | 53,9 | 61,98 | 62,2 | 59,98 |
| 19 | 62,17 | 54,4 | 62,48 | 62,19 | 60,31 |
| 20 | 61,99 | 54,16 | 61,8 | 61,95 | 59,97 |

## Seviye 21–30

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 21 | 9 | Rare +3 | 14 | 110 | 80 | 1 | Armadillo | 10863 | Karıncayiyen | 11307 |
| 22 | 9 | Rare +3 | 14 | 113 | 81 | 1 | Nautilus | 11172 | At Nalı Yengeci | 11628 |
| 23 | 9 | Rare +3 | 14 | 116 | 82 | 1 | Kaya Yengeci | 11466 | Dev İzopod | 11934 |
| 24 | 9 | Rare +4 | 16 | 129 | 91 | 1 | Turuncu Çıyan | 12750 | Böğü | 13270 |
| 25 | 10 | Rare +4 | 16 | 135 | 100 | 1 | Kum Akrebi | 13318 | İmparator Akrep | 13862 |
| 26 | 10 | Rare +4 | 16 | 138 | 101 | 1 | Leş Böceği | 13661 | İbrik Otu | 14219 |
| 27 | 10 | Rare +4 | 16 | 141 | 102 | 1 | Yeşil İguana | 13906 | Dikenli Kertenkele | 14474 |
| 28 | 10 | Rare +4 | 16 | 144 | 103 | 1 | Boynuzgaga | 14249 | Kuğu | 14831 |
| 29 | 10 | Rare +4 | 16 | 147 | 104 | 1 | Benekli Kedi | 14519 | Çakal | 15111 |
| 30 | 11 | Rare +4 | 16 | 153 | 113 | 1 | Çıngıraklı | 16190 | Mercan Yılanı | 16850 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 21 | 61,97 | 53,91 | 62,24 | 61,88 | 60,00 |
| 22 | 61,66 | 53,82 | 62,3 | 62,06 | 59,96 |
| 23 | 62,23 | 54,02 | 62,07 | 62,06 | 60,09 |
| 24 | 62,16 | 53,98 | 61,91 | 61,96 | 60,00 |
| 25 | 62,39 | 54,05 | 62,01 | 61,64 | 60,02 |
| 26 | 62,33 | 53,93 | 62,38 | 61,96 | 60,15 |
| 27 | 61,67 | 53,52 | 62 | 62,06 | 59,81 |
| 28 | 61,95 | 54,01 | 62,09 | 62,01 | 60,02 |
| 29 | 61,82 | 53,94 | 61,69 | 62,14 | 59,90 |
| 30 | 63,1 | 57,48 | 55,59 | 63,11 | 59,82 |

## Seviye 31–40

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 31 | 11 | Rare +4 | 16 | 156 | 114 | 1 | Tapir | 16547 | Okapi | 17223 |
| 32 | 11 | Epic +4 | 19 | 162 | 130 | 1 | Alageyik | 17174 | Misk Geyiği | 17876 |
| 33 | 11 | Epic +4 | 19 | 165 | 131 | 1 | Antilop | 17562 | Dağ Keçisi | 18278 |
| 34 | 11 | Epic +4 | 19 | 168 | 132 | 1 | Sekreter Kuşu | 17895 | Pabuçgaga | 18625 |
| 35 | 11 | Epic +4 | 19 | 171 | 133 | 1 | Kar Baykuşu | 18164 | Kızıl Çaylak | 18906 |
| 36 | 11 | Epic +4 | 19 | 174 | 134 | 1 | Gökdoğan | 18527 | Balık Kartalı | 19283 |
| 37 | 11 | Epic +4 | 19 | 177 | 135 | 1 | Sakallı Akbaba | 18831 | Kızıl Akbaba | 19599 |
| 38 | 12 | Epic +4 | 19 | 183 | 145 | 1 | Bal Porsuğu | 19433 | Tasmanya Canavarı | 20227 |
| 39 | 12 | Epic +4 | 19 | 186 | 146 | 1 | Yaban Domuzu | 19781 | Düğmeli Domuz | 20589 |
| 40 | 12 | Epic +5 | 21 | 202 | 158 | 1 | Dağ Koçu | 21398 | Yelkenli Kertenkele | 22272 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 31 | 63,16 | 57,61 | 56,08 | 63,21 | 60,02 |
| 32 | 63,16 | 57,13 | 55,59 | 63,14 | 59,75 |
| 33 | 63,37 | 57,61 | 55,7 | 63,88 | 60,14 |
| 34 | 63,25 | 57,46 | 56,47 | 63,26 | 60,11 |
| 35 | 63,63 | 57,26 | 55,77 | 63,7 | 60,09 |
| 36 | 63,23 | 57,64 | 56,26 | 63,58 | 60,18 |
| 37 | 63,64 | 57,62 | 56,41 | 63,52 | 60,30 |
| 38 | 63,77 | 57,22 | 56,1 | 63,61 | 60,17 |
| 39 | 63,37 | 57,69 | 56,22 | 63,42 | 60,17 |
| 40 | 63,06 | 57,14 | 55,74 | 62,97 | 59,73 |

## Seviye 41–50

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 41 | 12 | Epic +5 | 21 | 205 | 159 | 1 | Öküzbaşlı Antilop | 21727 | Ren Geyiği | 22613 |
| 42 | 12 | Epic +5 | 21 | 208 | 160 | 1 | Mandril | 22177 | Tepeli Devekuşu | 23083 |
| 43 | 12 | Epic +5 | 21 | 211 | 161 | 1 | Benekli Sırtlan | 22427 | Çizgili Sırtlan | 23343 |
| 44 | 12 | Epic +5 | 21 | 214 | 162 | 1 | Vaşak | 22751 | Karakulak | 23679 |
| 45 | 12 | Epic +5 | 21 | 220 | 163 | 2 | Varan | 24324 | Isırgan Kaplumbağa | 25316 |
| 46 | 13 | Epic +5 | 21 | 227 | 175 | 2 | Kaya Kartalı | 24990 | Harpi Kartalı | 26010 |
| 47 | 13 | Epic +5 | 21 | 230 | 176 | 2 | Mavi Ahtapot | 25313 | Müren | 26347 |
| 48 | 13 | Epic +5 | 21 | 233 | 177 | 2 | Piton | 25617 | Kral Kobra | 26663 |
| 49 | 13 | Epic +5 | 21 | 236 | 178 | 2 | Yaban Atı | 25999 | Kızıl Geyik | 27061 |
| 50 | 13 | Legendary +5 | 24 | 242 | 197 | 2 | Boğucu Sarmaşık | 28822 | Dişli Mantis | 29998 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 41 | 63,06 | 57,19 | 56,06 | 63,2 | 59,88 |
| 42 | 63,62 | 57,73 | 55,74 | 63,54 | 60,16 |
| 43 | 63,71 | 57,41 | 55,93 | 63,2 | 60,06 |
| 44 | 63,43 | 57,3 | 56,03 | 63,62 | 60,09 |
| 45 | 63,52 | 57,82 | 56,54 | 63,67 | 60,39 |
| 46 | 62,98 | 57,28 | 56,19 | 63,24 | 59,92 |
| 47 | 63,47 | 57,05 | 56,05 | 63,27 | 59,96 |
| 48 | 63,32 | 56,91 | 55,77 | 62,92 | 59,73 |
| 49 | 63,08 | 57,23 | 56,41 | 63,2 | 59,98 |
| 50 | 65,4 | 43,59 | 65,52 | 65,12 | 59,91 |

## Seviye 51–60

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 51 | 13 | Legendary +5 | 24 | 245 | 198 | 2 | Kutup Porsuğu | 29253 | And Kondoru | 30447 |
| 52 | 13 | Legendary +5 | 24 | 248 | 199 | 2 | Çita | 29576 | Bulutlu Pars | 30784 |
| 53 | 13 | Legendary +5 | 24 | 251 | 200 | 2 | Puma | 29924 | Dişi Aslan | 31146 |
| 54 | 14 | Legendary +5 | 24 | 258 | 213 | 2 | Kara Panter | 30801 | Jaguar | 32059 |
| 55 | 14 | Legendary +5 | 24 | 261 | 214 | 2 | Manda | 31149 | Misk Öküzü | 32421 |
| 56 | 14 | Legendary +5 | 24 | 264 | 215 | 2 | Komodo Ejderi | 31531 | Gavyal | 32819 |
| 57 | 14 | Legendary +5 | 24 | 267 | 216 | 2 | Fil Foku | 31791 | Mors | 33089 |
| 58 | 14 | Legendary +5 | 24 | 270 | 217 | 2 | Afrika Mandası | 32237 | Gaur | 33553 |
| 59 | 14 | Legendary +5 | 24 | 273 | 218 | 2 | Kılıç Diş | 32634 | Mastodon | 33966 |
| 60 | 14 | Legendary +6 | 26 | 291 | 232 | 2 | Alev Ejderi | 34765 | Asya Fili | 36185 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 51 | 65,54 | 43,54 | 65,59 | 65,67 | 60,09 |
| 52 | 65,23 | 43,55 | 65,35 | 65,15 | 59,82 |
| 53 | 65,3 | 43,56 | 65,88 | 65,41 | 60,04 |
| 54 | 65,49 | 43,6 | 65,77 | 65,28 | 60,04 |
| 55 | 65,52 | 43,4 | 65,61 | 65,54 | 60,02 |
| 56 | 65,8 | 43,59 | 65,61 | 65,77 | 60,19 |
| 57 | 65,21 | 43,59 | 65,12 | 65,29 | 59,80 |
| 58 | 65,58 | 43,46 | 65,69 | 65,66 | 60,10 |
| 59 | 65,47 | 43,51 | 65,66 | 65,48 | 60,03 |
| 60 | 65,73 | 43,58 | 65,73 | 65,75 | 60,20 |

## Seviye 61–70

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 61 | 14 | Legendary +6 | 26 | 294 | 233 | 2 | Bıçak Penguen | 35167 | Deniz Aslanı | 36603 |
| 62 | 15 | Legendary +6 | 26 | 302 | 247 | 2 | Kutup Kurdu | 36231 | Kar Leoparı | 37709 |
| 63 | 15 | Legendary +6 | 26 | 305 | 248 | 2 | Buzul Yengeci | 36480 | Sığın | 37970 |
| 64 | 15 | Legendary +6 | 26 | 308 | 249 | 2 | Kutup Ayısı | 36897 | Sibirya Kaplanı | 38403 |
| 65 | 15 | Legendary +6 | 26 | 311 | 250 | 2 | Tundra Bizonu | 36970 | Dev Bizon | 38480 |
| 66 | 15 | Legendary +6 | 26 | 314 | 251 | 2 | Donmuş Hayalet | 37495 | Tüylü Gergedan | 39025 |
| 67 | 15 | Legendary +6 | 26 | 317 | 252 | 2 | Buz Trolü | 37911 | Tüylü Mamut | 39459 |
| 68 | 15 | Legendary +6 | 26 | 320 | 253 | 2 | Beyaz Gergedan | 38313 | Afrika Fili | 39877 |
| 69 | 15 | Legendary +6 | 26 | 323 | 254 | 2 | Bozkır Mastodonu | 38538 | Dev Yaban Domuzu | 40112 |
| 70 | 15 | Legendary +7 | 28 | 328 | 269 | 2 | Buz Kraken | 39303 | Dev Kalamar | 40907 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 61 | 65,45 | 43,38 | 65,53 | 65,7 | 60,02 |
| 62 | 65,66 | 43,91 | 65,82 | 65,76 | 60,29 |
| 63 | 65,52 | 43,62 | 65,82 | 65,58 | 60,13 |
| 64 | 65,58 | 43,76 | 65,96 | 65,49 | 60,20 |
| 65 | 65,12 | 43,48 | 65,34 | 65,43 | 59,84 |
| 66 | 65,13 | 43,59 | 65,62 | 65,48 | 59,95 |
| 67 | 65,66 | 43,55 | 65,69 | 65,45 | 60,09 |
| 68 | 65,77 | 43,41 | 65,62 | 65,05 | 59,96 |
| 69 | 65,32 | 43,22 | 65,59 | 65,88 | 60,00 |
| 70 | 65,66 | 43,81 | 65,69 | 65,51 | 60,17 |

## Seviye 71–80

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 71 | 15 | Legendary +7 | 28 | 331 | 270 | 2 | Timsah | 39406 | Yeşil Anakonda | 41014 |
| 72 | 15 | Legendary +7 | 28 | 334 | 271 | 2 | Dağ Gorili | 39700 | Su Aygırı | 41320 |
| 73 | 15 | Legendary +7 | 28 | 337 | 272 | 2 | Bengal Kaplanı | 40263 | Beyaz Aslan | 41907 |
| 74 | 15 | Legendary +7 | 28 | 340 | 273 | 2 | Dehşet Kuşu | 40773 | Kılıç Dişli Kedi | 42437 |
| 75 | 15 | Legendary +7 | 28 | 343 | 274 | 2 | Argentavis | 41165 | Dev Boa | 42845 |
| 76 | 15 | Legendary +7 | 28 | 346 | 275 | 2 | Ankilozor | 41640 | Dev Yer Tembeli | 43340 |
| 77 | 15 | Legendary +7 | 28 | 349 | 276 | 2 | Triseratops | 41973 | Brakiyozor | 43687 |
| 78 | 15 | Legendary +7 | 28 | 352 | 277 | 2 | Spinozor | 42463 | Allozor | 44197 |
| 79 | 15 | Legendary +7 | 28 | 355 | 278 | 2 | Yıldırım Şahini | 42733 | Tiranozor | 44477 |
| 80 | 15 | Mythic +7 | 31 | 375 | 300 | 2 | Kaya Ejderi | 45119 | Alev Anka | 46961 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 71 | 65,3 | 43,57 | 65,16 | 65,23 | 59,81 |
| 72 | 65,04 | 43,45 | 64,84 | 64,79 | 59,53 |
| 73 | 65,39 | 43,6 | 65,77 | 65,53 | 60,07 |
| 74 | 65,89 | 43,93 | 65,93 | 65,61 | 60,34 |
| 75 | 62,87 | 51,14 | 63,13 | 62,82 | 59,99 |
| 76 | 63,12 | 50,67 | 63,24 | 62,76 | 59,95 |
| 77 | 63,09 | 51,49 | 62,89 | 62,85 | 60,08 |
| 78 | 63,31 | 50,88 | 62,96 | 63,37 | 60,13 |
| 79 | 63,23 | 51,24 | 62,91 | 62,93 | 60,08 |
| 80 | 63,06 | 50,97 | 63,16 | 63,02 | 60,05 |

## Seviye 81–90

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 81 | 15 | Mythic +7 | 31 | 378 | 301 | 2 | Korkuluk | 45526 | Maskeli Göçebe | 47384 |
| 82 | 15 | Mythic +7 | 31 | 381 | 302 | 2 | Veba Maskesi | 45795 | Cadı Kafatası | 47665 |
| 83 | 15 | Mythic +7 | 31 | 384 | 303 | 2 | Hayalet At | 46236 | Hayalet Kedi | 48124 |
| 84 | 15 | Mythic +7 | 31 | 387 | 304 | 2 | İskelet Kılıççı | 46496 | Kemik Okçu | 48394 |
| 85 | 15 | Mythic +7 | 31 | 390 | 305 | 2 | Zincir Hayaleti | 47089 | Kemik Yılan | 49011 |
| 86 | 15 | Mythic +7 | 31 | 393 | 306 | 2 | Piston Goril | 47383 | Android Samuray | 49317 |
| 87 | 15 | Mythic +7 | 31 | 396 | 307 | 2 | Cehennem Tazısı | 47501 | Boynuzlu Domuz | 49439 |
| 88 | 15 | Mythic +7 | 31 | 399 | 308 | 2 | Alev Okçusu | 48010 | Köz Cadısı | 49970 |
| 89 | 15 | Mythic +7 | 31 | 402 | 309 | 2 | Başsız Süvari | 48383 | Lanetli Şövalye | 50357 |
| 90 | 15 | Mythic +8 | 33 | 407 | 324 | 2 | Ölü Kral | 48863 | Kemik Minotor | 50857 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 81 | 62,77 | 50,75 | 63,04 | 62,89 | 59,86 |
| 82 | 62,95 | 50,96 | 63,26 | 62,86 | 60,01 |
| 83 | 63,27 | 50,86 | 63,19 | 62,95 | 60,07 |
| 84 | 63,07 | 50,98 | 63,07 | 63,23 | 60,09 |
| 85 | 63,05 | 50,85 | 63,4 | 63,54 | 60,21 |
| 86 | 63,15 | 51,2 | 62,8 | 63,04 | 60,05 |
| 87 | 62,84 | 50,29 | 62,64 | 62,84 | 59,65 |
| 88 | 62,55 | 50,66 | 62,87 | 62,76 | 59,71 |
| 89 | 62,81 | 50,91 | 62,88 | 62,94 | 59,88 |
| 90 | 63,07 | 50,41 | 62,85 | 62,87 | 59,80 |

## Seviye 91–100

| Sv. | Adet | Set | Parça gücü | Saldırı | Savunma | Yoldaş evrimi | Tür A | HP A | Tür B | HP B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 91 | 15 | Mythic +8 | 33 | 410 | 325 | 2 | Uzay Örümceği | 49284 | Tutulma Kelebeği | 51296 |
| 92 | 15 | Mythic +8 | 33 | 413 | 326 | 2 | Eter Vatozu | 49843 | Gece Çörteni | 51877 |
| 93 | 15 | Mythic +8 | 33 | 416 | 327 | 2 | Kâbus Soytarısı | 50132 | Dikişli Dev | 52178 |
| 94 | 15 | Mythic +8 | 33 | 419 | 328 | 2 | Kanatlı İblis | 50480 | Kanatlı Mürit | 52540 |
| 95 | 15 | Mythic +8 | 33 | 422 | 329 | 2 | Kızıl İblis | 50935 | Zincir İblisi | 53015 |
| 96 | 15 | Mythic +8 | 33 | 425 | 330 | 2 | Cehennem Şövalyesi | 51131 | Volkan Efendisi | 53219 |
| 97 | 15 | Mythic +8 | 33 | 428 | 331 | 2 | Ruh Biçen | 51680 | Vampir Lord | 53790 |
| 98 | 15 | Mythic +8 | 33 | 431 | 332 | 2 | Gölge İblisi | 51925 | Ay İblisi | 54045 |
| 99 | 15 | Mythic +8 | 33 | 434 | 333 | 2 | İskelet Ejder | 52254 | Altın Ejder | 54386 |
| 100 | 15 | Mythic +9 | 35 | 453 | 348 | 2 | Boşluk Hükümdarı | 54414 | Göksel Dehşet | 56636 |

| Sv. | Warrior sn | Rogue sn | Mage sn | Priest sn | Ort, sn |
| --- | --- | --- | --- | --- | --- |
| 91 | 63,18 | 50,78 | 62,92 | 63,06 | 59,98 |
| 92 | 63,37 | 50,5 | 63,34 | 62,78 | 60,00 |
| 93 | 63,08 | 51,3 | 62,85 | 62,95 | 60,05 |
| 94 | 63,24 | 51,24 | 63,27 | 63,05 | 60,20 |
| 95 | 63,23 | 50,74 | 63,03 | 63,37 | 60,09 |
| 96 | 62,87 | 50,45 | 63,09 | 63,1 | 59,88 |
| 97 | 63,38 | 50,55 | 63,09 | 63,2 | 60,06 |
| 98 | 63,34 | 50,47 | 63,02 | 62,8 | 59,91 |
| 99 | 62,94 | 50,77 | 62,93 | 63,05 | 59,92 |
| 100 | 63,05 | 50,95 | 63,15 | 62,73 | 59,97 |
