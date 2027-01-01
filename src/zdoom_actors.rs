//! Actors built into ZDoom-based ports, taken from the files that come with UZDoom 4.14.3.

/// Counted as kills, in any game
pub const MONSTERS: &str = "\
Acolyte AcolyteBlue AcolyteDGreen AcolyteGold AcolyteGray AcolyteLGreen AcolyteRed AcolyteRust
AcolyteShadow AcolyteTan AlienSpectre1 AlienSpectre2 AlienSpectre3 AlienSpectre4 AlienSpectre5
Arachnotron Archvile ArmoredFlemoidusBipedicus BaronOfHell Beast BetaSkull Bishop Cacodemon
CeilingTurret Centaur CentaurLeader CentaurMash ChaingunGuy ChexSoul ClericBoss Clink
CommanderKeen Crusader Cyberdemon Demon Demon1 Demon1Mash Demon2 Demon2Mash DoomImp Dragon
EntityBoss EntitySecond Ettin EttinMash Fatso FighterBoss FireDemon Flembrane FlemoidusBipedicus
FlemoidusCommonus FlemoidusCycloptisCommonus HellKnight Heresiarch HereticImp HereticImpLeader
IceGuy Inquisitor Ironlich Knight KnightGhost Korax Loremaster LostSoul MBFHelperDog Macil2
MageBoss Minotaur Mummy MummyGhost MummyLeader MummyLeaderGhost Oracle PainElemental Programmer
Reaver Revenant Sentinel Serpent SerpentLeader ShotgunGuy Snake Sorcerer1 Sorcerer2
SpectralMonster Spectre SpiderMastermind Stalker StealthArachnotron StealthArchvile StealthBaron
StealthCacodemon StealthChaingunGuy StealthDemon StealthDoomImp StealthFatso StealthHellKnight
StealthRevenant StealthShotgunGuy StealthZombieMan StrifeBishop Templar Wizard WolfensteinSS
Wraith WraithBuried ZombieMan
";
/// Counted as items, in any game
pub const ITEMS: &str = "\
Allmap ArmorBonus ArtiBoostArmor ArtiBoostMana ArtiDarkServant ArtiEgg ArtiFly ArtiHealingRadius
ArtiHealth ArtiInvisibility ArtiInvulnerability ArtiInvulnerability2 ArtiPork ArtiSpeedBoots
ArtiSuperHealth ArtiTeleport ArtiTeleportOther ArtiTimeBomb ArtiTomeOfPower ArtiTorch
BagOfHolding Berserk BlurSphere ComputerAreaMap EvilSceptre GlassOfWater HealthBonus Infrared
InvulnerabilitySphere Megasphere ScoreItem SlimeRepellent Soulsphere SuperMap
SuperchargeBreakfast UnholyBible
";
/// Type numbers maps use and their classes, in any game
pub const COMMON_EDNUMS: &str = "\
888=MBFHelperDog 9037=BetaSkull 9046=SecretTrigger
";
/// As `COMMON_EDNUMS`, in Doom
pub const DOOM_EDNUMS: &str = "\
5=BlueCard 6=YellowCard 7=SpiderMastermind 8=Backpack 9=ShotgunGuy 10=GibbedMarine
12=GibbedMarineExtra 13=RedCard 15=DeadMarine 16=Cyberdemon 17=CellPack 18=DeadZombieMan
19=DeadShotgunGuy 20=DeadDoomImp 21=DeadDemon 22=DeadCacodemon 23=DeadLostSoul 24=Gibs
25=DeadStick 26=LiveStick 27=HeadOnAStick 28=HeadsOnAStick 29=HeadCandles 30=TallGreenColumn
31=ShortGreenColumn 32=TallRedColumn 33=ShortRedColumn 34=Candlestick 35=Candelabra
36=HeartColumn 37=SkullColumn 38=RedSkull 39=YellowSkull 40=BlueSkull 41=EvilEye
42=FloatingSkull 43=TorchTree 44=BlueTorch 45=GreenTorch 46=RedTorch 47=Stalagtite 48=TechPillar
49=BloodyTwitch 50=Meat2 51=Meat3 52=Meat4 53=Meat5 54=BigTree 55=ShortBlueTorch
56=ShortGreenTorch 57=ShortRedTorch 58=Spectre 59=NonsolidMeat2 60=NonsolidMeat4
61=NonsolidMeat3 62=NonsolidMeat5 63=NonsolidTwitch 64=Archvile 65=ChaingunGuy 66=Revenant
67=Fatso 68=Arachnotron 69=HellKnight 70=BurningBarrel 71=PainElemental 72=CommanderKeen
73=HangNoGuts 74=HangBNoBrain 75=HangTLookingDown 76=HangTSkull 77=HangTLookingUp
78=HangTNoBrain 79=ColonGibs 80=SmallBloodPool 81=BrainStem 82=SuperShotgun 83=Megasphere
84=WolfensteinSS 85=TechLamp 86=TechLamp2 87=BossTarget 88=BossBrain 89=BossEye 2001=Shotgun
2002=Chaingun 2003=RocketLauncher 2004=PlasmaRifle 2005=Chainsaw 2006=BFG9000 2007=Clip
2008=Shell 2010=RocketAmmo 2011=Stimpack 2012=Medikit 2013=Soulsphere 2014=HealthBonus
2015=ArmorBonus 2016=EvilSceptre 2017=UnholyBible 2018=GreenArmor 2019=BlueArmor
2022=InvulnerabilitySphere 2023=Berserk 2024=BlurSphere 2025=RadSuit 2026=Allmap 2028=Column
2035=ExplosiveBarrel 2045=Infrared 2046=RocketBox 2047=Cell 2048=ClipBox 2049=ShellBox
3001=DoomImp 3002=Demon 3003=BaronOfHell 3004=Zombieman 3005=Cacodemon 3006=LostSoul 5010=Pistol
5050=Stalagmite 9050=StealthArachnotron 9051=StealthArchvile 9052=StealthBaron
9053=StealthCacodemon 9054=StealthChaingunGuy 9055=StealthDemon 9056=StealthHellKnight
9057=StealthDoomImp 9058=StealthFatso 9059=StealthRevenant 9060=StealthShotgunGuy
9061=StealthZombieMan 9100=ScriptedMarine 9101=MarineFist 9102=MarineBerserk 9103=MarineChainsaw
9104=MarinePistol 9105=MarineShotgun 9106=MarineSSG 9107=MarineChaingun 9108=MarineRocket
9109=MarinePlasma 9110=MarineRailgun 9111=MarineBFG
";
/// As `COMMON_EDNUMS`, in Heretic
pub const HERETIC_EDNUMS: &str = "\
5=HereticImpLeader 6=Ironlich 7=Sorcerer1 8=BagOfHolding 9=Minotaur 10=GoldWandAmmo
12=GoldWandHefty 13=MaceAmmo 15=Wizard 16=MaceHefty 17=SkullHang70 18=CrossbowAmmo
19=CrossbowHefty 20=SkullRodAmmo 21=SkullRodHefty 22=PhoenixRodAmmo 23=PhoenixRodHefty
24=SkullHang60 25=SkullHang45 26=SkullHang35 27=SerpentTorch 28=Chandelier 29=SmallPillar
30=ArtiEgg 31=EnchantedShield 32=ArtiSuperHealth 33=ArtiTorch 34=ArtiTimeBomb 35=SuperMap
36=ArtiTeleport 37=StalagmiteSmall 38=StalagmiteLarge 39=StalactiteSmall 40=StalactiteLarge
41=SoundWaterfall 42=SoundWind 43=PodGenerator 44=Barrel 45=MummyLeader 46=MummyLeaderGhost
47=BrownPillar 48=Moss1 49=Moss2 50=WallTorch 51=HangingCorpse 52=TeleGlitterGenerator2
53=Blaster 54=BlasterAmmo 55=BlasterHefty 56=BossSpot 64=Knight 65=KnightGhost 66=HereticImp
68=Mummy 69=MummyGhost 70=Beast 73=KeyGreen 74=TeleGlitterGenerator1 75=ArtiInvisibility
76=FireBrazier 79=KeyBlue 80=KeyYellow 81=CrystalVial 82=ArtiHealth 83=ArtiFly
84=ArtiInvulnerability 85=SilverShield 86=ArtiTomeOfPower 87=Volcano 90=Clink 92=Snake
94=KeyGizmoBlue 95=KeyGizmoGreen 96=KeyGizmoYellow 118=Bridge 1200=HereticSoundSequence1
1201=HereticSoundSequence2 1202=HereticSoundSequence3 1203=HereticSoundSequence4
1204=HereticSoundSequence5 1205=HereticSoundSequence6 1206=HereticSoundSequence7
1207=HereticSoundSequence8 1208=HereticSoundSequence9 1209=HereticSoundSequence10 2001=Crossbow
2002=MaceSpawner 2003=PhoenixRod 2004=SkullRod 2005=Gauntlets 2035=Pod 9042=GoldWand
";
