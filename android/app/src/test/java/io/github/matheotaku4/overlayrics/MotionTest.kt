package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.overlay.BetterLyricsMotion
import io.github.matheotaku4.overlayrics.overlay.FocusTransition
import io.github.matheotaku4.overlayrics.overlay.ScrollCurves
import io.github.matheotaku4.overlayrics.overlay.Transition
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MotionTest {
    private val m = BetterLyricsMotion

    // ------------------------------------------------------------------ easings

    @Test
    fun cubicBezierEndpointsAndReferenceValues() {
        assertEquals(0f, m.EASE(0f), 1e-6f)
        assertEquals(1f, m.EASE(1f), 1e-6f)
        // `ease` de CSS : à mi-chemin, y ≈ 0,802.
        assertEquals(0.802f, m.EASE(0.5f), 0.01f)
        // `ease-in-out` est antisymétrique : y(0,5) = 0,5.
        assertEquals(0.5f, m.EASE_IN_OUT(0.5f), 1e-4f)
        assertEquals(0f, m.EASE_IN_OUT(0f), 1e-6f)
        assertEquals(1f, m.EASE_IN_OUT(1f), 1e-6f)
        // Défilement : y(0,5) ≈ 0,38 (courbe cubic-bezier(0.86, 0, 0.2, 1)).
        assertEquals(0.38f, m.SCROLL_EASE(0.5f), 0.03f)
        assertEquals(0f, m.SCROLL_EASE(0f), 1e-6f)
        assertEquals(1f, m.SCROLL_EASE(1f), 1e-6f)
        // Les alias appellent les mêmes courbes.
        assertEquals(m.EASE(0.3f), m.ease(0.3f), 1e-6f)
        assertEquals(m.EASE_IN_OUT(0.3f), m.easeInOut(0.3f), 1e-6f)
        assertEquals(m.SCROLL_EASE(0.3f), m.scrollEase(0.3f), 1e-6f)
        // Monotonie.
        var prev = -1f
        for (i in 0..20) {
            val y = m.SCROLL_EASE(i / 20f)
            assertTrue("monotone à $i", y >= prev - 1e-5f)
            prev = y
        }
    }

    // -------------------------------------------------------------------- focus

    @Test
    fun focusListInterpolatesLinearlyAndClamps() {
        val list = floatArrayOf(1f, 0.9f, 0.73f, 0.48f, 0.25f)
        assertEquals(1f, m.focusListAt(list, -3f), 1e-6f)
        assertEquals(1f, m.focusListAt(list, 0f), 1e-6f)
        assertEquals(0.815f, m.focusListAt(list, 1.5f), 1e-5f)
        assertEquals(0.25f, m.focusListAt(list, 4f), 1e-6f)
        assertEquals(0.25f, m.focusListAt(list, 9f), 1e-6f)
        assertEquals(0.73f, m.focusListAt(list, 2f), 1e-6f)
    }

    @Test
    fun focusLookMatchesDocumentedLists() {
        val active = m.focusLook(0f, 44f)
        assertEquals(1f, active.opacity, 1e-5f)
        assertEquals(0f, active.blurPx, 1e-5f)
        assertEquals(1f, active.scale, 1e-5f)

        val next = m.focusLook(1f, 40f)
        assertEquals(0.9f, next.opacity, 1e-5f)
        assertEquals(0f, next.blurPx, 1e-5f)
        assertEquals(0.95f, next.scale, 1e-5f)

        val before = m.focusLook(-1f, 40f)
        assertEquals(0.78f, before.opacity, 1e-5f)
        assertEquals(0.95f, before.scale, 1e-5f)

        val far = m.focusLook(2f, 40f)
        assertEquals(0.73f, far.opacity, 1e-5f)

        val farther = m.focusLook(3f, 40f)
        assertEquals(0.48f, farther.opacity, 1e-5f)
        assertEquals(0.4f, farther.blurPx, 1e-4f)

        val farthest = m.focusLook(4f, 40f)
        assertEquals(0.25f, farthest.opacity, 1e-5f)
        assertEquals(1f, farthest.blurPx, 1e-4f)

        val beforeFar = m.focusLook(-2f, 40f)
        assertEquals(0.45f, beforeFar.opacity, 1e-5f)
        assertEquals(0f, beforeFar.blurPx, 1e-5f)
    }

    @Test
    fun focusBlurScalesWithFontAndIsCapped() {
        assertEquals(0.4f, m.focusLook(3f, 40f).blurPx, 1e-4f)
        assertEquals(0.8f, m.focusLook(3f, 80f).blurPx, 1e-4f)
        // Petite police : facteur minimal 0,5.
        assertEquals(0.2f, m.focusLook(3f, 10f).blurPx, 1e-4f)
        // Plafond 6,25 px.
        assertEquals(6.25f, m.focusLook(4f, 1000f).blurPx, 1e-4f)
    }

    @Test
    fun focusLookInterpolatesWithEaseInOut() {
        // distance 1,5 : ease-in-out(0,5) = 0,5 → opacité 0,9 + (0,73 - 0,9) × 0,5.
        val half = m.focusLook(1.5f, 40f)
        assertEquals(0.815f, half.opacity, 1e-4f)
        assertEquals(0.95f, half.scale, 1e-5f)
        // Avant la ligne active : 0,78 → 0,45.
        val beforeHalf = m.focusLook(-1.5f, 40f)
        assertEquals(0.615f, beforeHalf.opacity, 1e-4f)
    }

    // -------------------------------------------------------------------- words

    @Test
    fun sweepEdgesFollowSwipeWindow() {
        // Le balayage commence 10 % avant le mot : [-0,2, -0,1].
        val before = m.sweepEdges(0L, 1000L, 2000L)
        assertEquals(-0.2f, before[0], 1e-5f)
        assertEquals(-0.1f, before[1], 1e-5f)
        // À t = début + 0,6 × durée : p = 0,7 / 1,6 = 0,4375.
        val mid = m.sweepEdges(1600L, 1000L, 2000L)
        assertEquals(0.5f, mid[0], 1e-4f)
        assertEquals(0.6f, mid[1], 1e-4f)
        // La largeur du bord doux reste 0,1 (10 % du mot).
        assertEquals(0.1f, mid[1] - mid[0], 1e-5f)
        // Terminé à t = début + 1,5 × durée : [1,4, 1,5].
        val done = m.sweepEdges(2500L, 1000L, 2000L)
        assertEquals(1.4f, done[0], 1e-5f)
        assertEquals(1.5f, done[1], 1e-5f)
        val after = m.sweepEdges(9000L, 1000L, 2000L)
        assertEquals(1.4f, after[0], 1e-5f)
        assertEquals(1.5f, after[1], 1e-5f)
    }

    @Test
    fun sweepEdgesZeroDurationIsStep() {
        val before = m.sweepEdges(999L, 1000L, 1000L)
        assertEquals(-0.2f, before[0], 1e-6f)
        assertEquals(-0.1f, before[1], 1e-6f)
        val at = m.sweepEdges(1000L, 1000L, 1000L)
        assertEquals(1.4f, at[0], 1e-6f)
        assertEquals(1.5f, at[1], 1e-6f)
    }

    @Test
    fun fadesUseDocumentedDurations() {
        assertEquals(0f, m.fadeIn(1000L, 1000L), 1e-6f)
        assertEquals(1f, m.fadeIn(1330L, 1000L), 1e-5f)
        assertEquals(0f, m.fadeIn(900L, 1000L), 1e-6f)
        // À mi-durée : ease(0,5) ≈ 0,802.
        assertEquals(0.802f, m.fadeIn(1000L + 165L, 1000L), 0.01f)

        assertEquals(1f, m.fadeOut(0L), 1e-6f)
        assertEquals(1f, m.fadeOut(-50L), 1e-6f)
        assertEquals(0f, m.fadeOut(500L), 1e-6f)
        assertEquals(0f, m.fadeOut(900L), 1e-6f)
        assertEquals(1f - 0.802f, m.fadeOut(250L), 0.01f)
    }

    @Test
    fun glowRadiusDecaysFromEightThirdsEmToZero() {
        assertEquals(0.8f / 3f, m.glowRadiusEm(1000L, 1000L, 2000L), 1e-5f)
        assertEquals(0.8f / 3f, m.glowRadiusEm(500L, 1000L, 2000L), 1e-5f)
        // Durée 1000 ms → halo 1200 ms (minimum).
        assertEquals(0f, m.glowRadiusEm(2200L, 1000L, 2000L), 1e-6f)
        // Durée 2000 ms → halo 2400 ms : encore visible à +1200 ms.
        val mid = m.glowRadiusEm(2200L, 1000L, 3000L)
        assertTrue(mid > 0f)
        assertEquals(0.8f / 3f * (1f - 0.802f), mid, 0.01f)
        assertEquals(0f, m.glowRadiusEm(3400L, 1000L, 3000L), 1e-6f)
    }

    @Test
    fun wobblePeaksThenReturnsToRest() {
        val start = m.wobble(1000L, 1000L)
        assertEquals(0f, start.translateEm, 1e-6f)
        assertEquals(1f, start.scaleX, 1e-6f)
        // Après 1 s : repos.
        val done = m.wobble(2000L, 1000L)
        assertEquals(0f, done.translateEm, 1e-6f)
        assertEquals(1f, done.scaleX, 1e-6f)
        // À 500 ms, ease(0,5) ≈ 0,802 > 0,75 : déjà revenu au repos.
        val settled = m.wobble(1500L, 1000L)
        assertEquals(0f, settled.translateEm, 1e-6f)
        assertEquals(1f, settled.scaleX, 1e-6f)
        // Bornes sur toute la durée, avec un pic proche de 0,05 em / 1,025.
        var maxDx = 0f
        var maxScale = 1f
        var minScale = 1f
        for (elapsed in 0..1000 step 5) {
            val w = m.wobble(1000L + elapsed, 1000L)
            assertTrue("dx $elapsed", w.translateEm >= -1e-6f && w.translateEm <= 0.05f + 1e-5f)
            assertTrue("scale $elapsed", w.scaleX >= 1f - 1e-6f && w.scaleX <= 1.025f + 1e-5f)
            maxDx = maxOf(maxDx, w.translateEm)
            maxScale = maxOf(maxScale, w.scaleX)
            minScale = minOf(minScale, w.scaleX)
        }
        assertTrue("pic proche de 0,05 em (vu $maxDx)", maxDx > 0.04f)
        assertTrue("pic proche de 1,025 (vu $maxScale)", maxScale > 1.02f)
        assertEquals(1f, minScale, 1e-5f)
    }

    @Test
    fun letterWaveRisesToCrestThenSettles() {
        val before = m.letterWave(999L, 1000L, 900L, longWord = false)
        assertEquals(0f, before.liftEm, 1e-6f)
        assertEquals(1f, before.swell, 1e-6f)
        // À 40 % (crest) : soulèvement 6 %.
        val crest = m.letterWave(1000L + 360L, 1000L, 900L, longWord = false)
        assertEquals(0.06f, crest.liftEm, 1e-4f)
        assertEquals(1f, crest.swell, 1e-5f)
        // Note longue : grossissement × 1,08 au crest.
        val crestLong = m.letterWave(1000L + 360L, 1000L, 900L, longWord = true)
        assertEquals(1.08f, crestLong.swell, 1e-4f)
        // À mi-vague (p = 0,7) : ease-in-out(0,5) = 0,5 → 5,5 %, échelle 1,04.
        val mid = m.letterWave(1000L + 630L, 1000L, 900L, longWord = true)
        assertEquals(0.055f, mid.liftEm, 1e-4f)
        assertEquals(1.04f, mid.swell, 1e-4f)
        // Fin : retombée 5 %, échelle 1.
        val end = m.letterWave(1900L, 1000L, 900L, longWord = true)
        assertEquals(0.05f, end.liftEm, 1e-4f)
        assertEquals(1f, end.swell, 1e-4f)
        // Montée à mi-pente (p = 0,2) : ease-in-out(0,5) = 0,5 → 3 %.
        val rise = m.letterWave(1000L + 180L, 1000L, 900L, longWord = false)
        assertEquals(0.03f, rise.liftEm, 1e-4f)
        assertEquals(1f, rise.swell, 1e-5f)
    }

    @Test
    fun planLetterWaveFollowsSwipe() {
        // 4 lettres, mot de 1000 ms : le balayage dure 1600 ms, part 100 ms avant.
        val waves = m.planLetterWave(4, 1000L, 1000f * 1.6f, 1000f * 0.1f, 900L)
        assertEquals(4, waves.size)
        assertEquals(-10f, waves[0].delayMs, 1e-3f)
        assertEquals(240f, waves[1].delayMs, 1e-3f)
        assertEquals(490f, waves[2].delayMs, 1e-3f)
        assertEquals(740f, waves[3].delayMs, 1e-3f)
        for (w in waves) assertEquals(900f, w.durationMs, 1e-3f)
        // Les décalages augmentent de lettre en lettre.
        for (i in 1 until waves.size) assertTrue(waves[i].delayMs > waves[i - 1].delayMs)

        // Cas dégénéré : pas de balayage → répartition uniforme sur le mot.
        val even = m.planLetterWave(3, 900L, 0f, 0f, 900L)
        assertEquals(3, even.size)
        assertEquals(0f, even[0].delayMs, 1e-4f)
        assertEquals(300f, even[1].delayMs, 1e-4f)
        assertEquals(600f, even[2].delayMs, 1e-4f)
        assertEquals(900f, even[0].durationMs, 1e-4f)

        assertTrue(m.planLetterWave(0, 1000L, 1600f, 100f, 900L).isEmpty())
    }

    @Test
    fun instrumentalDotStaysInDocumentedRange() {
        // À t = 0, index 0 : sin(0) = 0 → 0,72 + 0,38 × 0,25 = 0,815.
        assertEquals(0.815f, m.instrumentalDot(0L, 0), 1e-4f)
        // Quart de période : sin(π/2) = 1 → 1,10.
        assertEquals(1.10f, m.instrumentalDot(m.INSTRUMENTAL_PERIOD_MS / 4, 0), 1e-4f)
        // Trois quarts : sin(3π/2) = -1 → 0,72.
        assertEquals(0.72f, m.instrumentalDot(m.INSTRUMENTAL_PERIOD_MS * 3 / 4, 0), 1e-4f)
        var minV = Float.MAX_VALUE
        var maxV = -Float.MAX_VALUE
        for (t in 0..2200 step 25) {
            for (i in 0..2) {
                val v = m.instrumentalDot(t.toLong(), i)
                assertTrue(v in 0.72f..1.10f)
                minV = minOf(minV, v)
                maxV = maxOf(maxV, v)
            }
        }
        assertTrue("amplitude (vu $minV..$maxV)", maxV - minV > 0.3f)
        // Les points sont décalés en phase.
        assertTrue(m.instrumentalDot(0L, 0) != m.instrumentalDot(0L, 1))
    }

    // ------------------------------------------------------------------- scroll

    @Test
    fun scrollDurationsMatchBetterLyricsFormulas() {
        // Ligne active : 750 + ln(2) × 80 + 20 ≈ 825,45 ms → 825.
        assertEquals(825L, m.scrollDurationMs("active", 0, differential = true))
        assertEquals(825L, m.scrollDurationMs("active", 0, differential = false))
        // Au-dessus : 750 + min(distance, 6) × 20.
        assertEquals(770L, m.scrollDurationMs("above", 1, differential = true))
        assertEquals(790L, m.scrollDurationMs("above", 2, differential = true))
        assertEquals(870L, m.scrollDurationMs("above", 6, differential = true))
        assertEquals(870L, m.scrollDurationMs("above", 12, differential = true))
        // En dessous (et partout en mouvement réduit) : formule logarithmique.
        assertEquals(877L, m.scrollDurationMs("below", 1, differential = true))
        assertEquals(920L, m.scrollDurationMs("below", 2, differential = true))
        assertEquals(877L, m.scrollDurationMs("above", 1, differential = false))
        assertTrue(m.scrollDurationMs("below", 4, differential = true) > m.scrollDurationMs("active", 0, differential = true))
    }

    @Test
    fun scrollSideDependsOnDirection() {
        assertEquals("active", m.scrollSide(0, -150f))
        assertEquals("active", m.scrollSide(0, 150f))
        // Le contenu monte (delta négatif) : une ligne au-dessus (index < 0) est au-dessous.
        assertEquals("below", m.scrollSide(-1, -100f))
        assertEquals("above", m.scrollSide(-1, 100f))
        assertEquals("above", m.scrollSide(1, -100f))
        assertEquals("below", m.scrollSide(1, 100f))
    }

    @Test
    fun staggerScaleKeepsLinesTogether() {
        assertEquals(1f, m.staggerScale(100f, 400f, continuesEngineScroll = true), 1e-6f)
        assertEquals(0.25f, m.staggerScale(100f, 400f, continuesEngineScroll = false), 1e-6f)
        assertEquals(1f, m.staggerScale(100f, 0f, continuesEngineScroll = false), 1e-6f)
        assertEquals(1f, m.staggerScale(1000f, 400f, continuesEngineScroll = false), 1e-6f)
    }

    @Test
    fun planLineScrollGivesPerLineTimings() {
        val lines = listOf(
            BetterLyricsMotion.ScrollLine(top = 0f, height = 100f),
            BetterLyricsMotion.ScrollLine(top = 100f, height = 100f),
            BetterLyricsMotion.ScrollLine(top = 200f, height = 100f),
            BetterLyricsMotion.ScrollLine(top = 2000f, height = 100f), // hors de la bande visible
        )
        val plan = m.planLineScroll(
            lines, activeIndex = 1, fromTop = 0f, toTop = 100f, viewportH = 300f,
            differentialEffects = true, continuesEngineScroll = true,
        )
        assertEquals(3, plan.size)
        assertEquals(0, plan[0].lineIndex)
        assertEquals("above", plan[0].role)
        assertEquals(770L, plan[0].durationMs)
        assertEquals(1, plan[1].lineIndex)
        assertEquals("active", plan[1].role)
        assertEquals(825L, plan[1].durationMs)
        assertEquals(2, plan[2].lineIndex)
        assertEquals("below", plan[2].role)
        assertEquals(877L, plan[2].durationMs)

        // Déplacement plus grand, sans continuité : durées écartées (scale 0,25).
        val staggered = m.planLineScroll(
            lines, activeIndex = 1, fromTop = 0f, toTop = 400f, viewportH = 300f,
            differentialEffects = true, continuesEngineScroll = false,
        )
        assertEquals(3, staggered.size)
        val active = staggered.first { it.lineIndex == 1 }.durationMs
        val above = staggered.first { it.lineIndex == 0 }.durationMs
        val below = staggered.first { it.lineIndex == 2 }.durationMs
        assertEquals(825L, active)
        assertEquals(811L, above)
        assertEquals(838L, below)

        // Plein écartement forcé : mêmes durées que sans interruption.
        val forced = m.planLineScroll(
            lines, activeIndex = 1, fromTop = 0f, toTop = 400f, viewportH = 300f,
            differentialEffects = true, continuesEngineScroll = false, forceFullStagger = true,
        )
        assertEquals(770L, forced.first { it.lineIndex == 0 }.durationMs)
        assertEquals(877L, forced.first { it.lineIndex == 2 }.durationMs)

        // Index invalide : plan vide.
        assertTrue(m.planLineScroll(lines, 9, 0f, 100f, 300f, true, true).isEmpty())
        assertTrue(m.planLineScroll(lines, -1, 0f, 100f, 300f, true, true).isEmpty())
    }

    private fun sampleTimings() = listOf(
        BetterLyricsMotion.LineTiming(startMs = 1000L, durationMs = 2000L, top = 0f, height = 100f),
        BetterLyricsMotion.LineTiming(startMs = 5000L, durationMs = 2000L, top = 100f, height = 100f),
        BetterLyricsMotion.LineTiming(startMs = 12000L, durationMs = 2000L, top = 200f, height = 100f),
    )

    @Test
    fun focusedLinesFollowTimelineWithAnticipation() {
        val t = sampleTimings()
        // Pile au début de la ligne 0.
        assertEquals(listOf(0), m.focusedLines(t, 1000L, 540L))
        // 540 ms avant la ligne 1 : la ligne 0 est encore suivie.
        assertEquals(listOf(0, 1), m.focusedLines(t, 4460L, 540L))
        // Pendant la ligne 1 : seule la ligne 1 est suivie (la 0 est finie).
        assertEquals(listOf(1), m.focusedLines(t, 7000L, 540L))
        // Juste avant la ligne 2 : la 1 est encore suivie, la 2 anticipée.
        assertEquals(listOf(1, 2), m.focusedLines(t, 11460L, 540L))
        // Après la fin de la ligne 2.
        assertEquals(listOf(2), m.focusedLines(t, 15000L, 540L))
        // Avant tout : rien.
        assertTrue(m.focusedLines(t, 0L, 540L).isEmpty())
    }

    @Test
    fun scrollDecisionCentersLeadLineAtTargetRatio() {
        val t = sampleTimings()
        // À 4600 ms (ligne 1 anticipée, la ligne 0 n'est plus chantée à moins de 500 ms de la fin).
        val d = m.computeScrollDecision(t, 300f, 0.37f, 4600L, 540L, 500L)
        assertNotNull(d)
        d!!
        assertEquals(1, d.lead)
        assertEquals(listOf(0, 1), d.followed)
        assertEquals(listOf(1), d.sung)
        assertEquals(1, d.anchor)
        // Centre moyen 150 - 37 % de 300 = 39, borné par la ligne 1.
        assertEquals(39f, d.toScrollTop, 1e-3f)

        // Au début de la ligne 0 : cible bornée par le haut de la ligne 0.
        val start = m.computeScrollDecision(t, 300f, 0.37f, 1000L, 540L, 500L)!!
        assertEquals(0, start.lead)
        assertEquals(listOf(0), start.followed)
        assertEquals(listOf(0), start.sung)
        assertEquals(0, start.anchor)
        assertEquals(-61f, start.toScrollTop, 1e-3f)

        // Panneau : ratio 40 % → centre - 120 = 30.
        val panel = m.computeScrollDecision(t, 300f, 0.40f, 4600L, 540L, 500L)!!
        assertEquals(30f, panel.toScrollTop, 1e-3f)

        // Liste vide : aucune décision.
        assertNull(m.computeScrollDecision(emptyList(), 300f, 0.37f, 0L, 540L, 500L))
    }

    @Test
    fun scrollCurvesSumAdditiveTranslations() {
        val curves = ScrollCurves()
        val linear: (Float) -> Float = { it }
        curves.add(nowMs = 0L, deltaPx = 100f, durationMs = 1000f, easing = linear)
        assertEquals(100f, curves.offset(0L), 1e-4f)
        assertEquals(50f, curves.offset(500L), 1e-4f)
        assertEquals(25f, curves.offset(750L), 1e-4f)
        // Terminée : plus rien (courbe expirée à 1000 ms).
        assertEquals(0f, curves.offset(1000L), 1e-4f)
        assertEquals(0f, curves.offset(1500L), 1e-4f)

        // Deux courbes qui se chevauchent : leurs translations s'additionnent.
        curves.clear()
        curves.add(0L, 100f, 1000f, linear)
        curves.add(500L, -60f, 1000f, linear)
        // À 500 ms : 50 (première) + -60 (début de la seconde) = -10.
        assertEquals(-10f, curves.offset(500L), 1e-4f)
        // À 1000 ms : la première est finie, la seconde en est à 50 % : -30.
        assertEquals(-30f, curves.offset(1000L), 1e-4f)
        // À 1500 ms : tout est fini.
        assertEquals(0f, curves.offset(1500L), 1e-4f)

        // Élagage : les courbes expirées disparaissent, les autres restent.
        curves.prune(1200L)
        assertEquals(-18f, curves.offset(1200L), 1e-4f)
        curves.prune(2000L)
        assertEquals(0f, curves.offset(1500L), 1e-4f)
    }

    @Test
    fun transitionRetargetsFromCurrentValueAndSnaps() {
        val tr = Transition(0f)
        tr.retarget(10f, nowMs = 100L, durationMs = 1000f, easing = m.EASE)
        assertEquals(0f, tr.value(100L), 1e-6f)
        assertEquals(0f, tr.value(0L), 1e-6f)
        assertEquals(8.02f, tr.value(600L), 0.01f)
        assertEquals(10f, tr.value(1100L), 1e-5f)
        assertEquals(10f, tr.value(2000L), 1e-5f)

        // Même cible : la transition en cours n'est pas relancée.
        tr.retarget(10f, nowMs = 1100L, durationMs = 1000f, easing = m.EASE)
        assertEquals(10f, tr.value(1100L), 1e-5f)

        // Nouvelle cible en cours de route : repart de la valeur courante.
        val tr2 = Transition(0f)
        val linear: (Float) -> Float = { it }
        tr2.retarget(10f, 0L, 1000f, linear)
        assertEquals(5f, tr2.value(500L), 1e-4f)
        tr2.retarget(0f, 500L, 1000f, linear)
        assertEquals(5f, tr2.value(500L), 1e-4f)
        assertEquals(3.75f, tr2.value(750L), 1e-4f)
        assertEquals(2.5f, tr2.value(1000L), 1e-4f)
        assertEquals(0f, tr2.value(1500L), 1e-5f)

        // Snap : valeur immédiate, plus d'animation.
        tr2.snap(4f)
        assertEquals(4f, tr2.value(1500L), 1e-6f)
        assertEquals(4f, tr2.value(9999L), 1e-6f)
    }

    @Test
    fun focusTransitionUsesLineScaleAndFocusDurations() {
        val ft = FocusTransition()
        ft.snap(BetterLyricsMotion.FocusLook(1f, 0f, 1f))
        assertEquals(1f, ft.look(0L).opacity, 1e-5f)
        assertEquals(1f, ft.look(0L).scale, 1e-5f)

        val target = BetterLyricsMotion.FocusLook(0.9f, 0.4f, 0.95f)
        ft.retarget(target, nowMs = 0L)
        // Au départ : rien n'a encore bougé.
        val atStart = ft.look(0L)
        assertEquals(1f, atStart.opacity, 1e-5f)
        assertEquals(0f, atStart.blurPx, 1e-5f)
        assertEquals(1f, atStart.scale, 1e-5f)
        // L'échelle est finie à 166 ms ; l'opacité (360 ms) est encore en cours.
        val mid = ft.look(166L)
        assertEquals(0.95f, mid.scale, 1e-4f)
        assertTrue(mid.opacity > 0.9f && mid.opacity < 1f)
        assertTrue(mid.blurPx > 0f && mid.blurPx < 0.4f)
        // À 360 ms : tout est arrivé.
        val done = ft.look(360L)
        assertEquals(0.9f, done.opacity, 1e-4f)
        assertEquals(0.4f, done.blurPx, 1e-4f)
        assertEquals(0.95f, done.scale, 1e-4f)
        val later = ft.look(5000L)
        assertEquals(0.9f, later.opacity, 1e-4f)

        // Les valeurs renvoyées restent bornées.
        val clamped = FocusTransition()
        clamped.snap(BetterLyricsMotion.FocusLook(5f, -3f, 9f))
        val look = clamped.look(0L)
        assertEquals(1f, look.opacity, 1e-5f)
        assertEquals(0f, look.blurPx, 1e-5f)
        assertEquals(1.2f, look.scale, 1e-5f)
        assertFalse(look.opacity < 0f)
    }
}
