var g=Java.type("com.badlogic.gdx.Gdx");
g.files=new (Java.type("com.badlogic.gdx.backends.lwjgl.LwjglFiles"))();
var c=Java.type("com.megacrit.cardcrawl.saveAndContinue.SaveAndContinue");
var m=c.class.getDeclaredMethod("loadSaveString",Java.type("java.lang.String").class);
m.setAccessible(true);
// Preserve the game's signed 64-bit seed by passing its JSON straight through.
print(m.invoke(null,"run"));
