package io.github.snovader.tafla.test;

import net.jqwik.api.Property;
import net.jqwik.api.lifecycle.AddLifecycleHook;

import java.lang.annotation.*;

/**
 * A property of every struct of {@link GeneratedCode#STRUCTS}, which runs all its tries for each
 * struct in turn, as {@link ForEveryGenerated} describes. The property takes the struct as a
 * {@link GeneratedStruct} parameter, and its providers find it with
 * {@link ForEveryGenerated#struct()}.
 */
@Target(ElementType.METHOD)
@Retention(RetentionPolicy.RUNTIME)
@Property
@AddLifecycleHook(ForEveryGenerated.class)
@interface ForEveryStruct {}
