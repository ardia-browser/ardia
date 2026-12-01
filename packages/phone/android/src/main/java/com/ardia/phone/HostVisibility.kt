package com.ardia.phone

import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.lang.ref.WeakReference

internal class HostVisibility(private val shown: () -> Unit, private val hidden: () -> Unit) : DefaultLifecycleObserver {
    private var watched: WeakReference<LifecycleOwner>? = null

    fun watch(owner: LifecycleOwner?) {
        val before = watched?.get()
        if (before === owner) return
        before?.lifecycle?.removeObserver(this)
        watched = owner?.let(::WeakReference)
        owner?.lifecycle?.addObserver(this)
    }

    override fun onStart(owner: LifecycleOwner) {
        if (watched?.get() === owner) shown()
    }

    override fun onStop(owner: LifecycleOwner) {
        if (watched?.get() === owner) hidden()
    }
}
